//! xHCI USB HID boot mouse and keyboard transport.
//!
//! The Ring 3 owner uses scoped MMIO, DMA and a terminal PCI fence.
//! Each HID device has its own slot, EP0 and interrupt-IN endpoint.
//! The service polls a shared event ring and resubmits completed reports.

use core::mem::MaybeUninit;
use core::ptr::{addr_of, addr_of_mut, read_volatile, write_volatile};
use core::sync::atomic::{compiler_fence, Ordering};
use storage::storage_log;
pub(crate) use storage::storage_log as storage_evidence;
use sunlight_block::usb_msc;
use sunlight_usb_mouse::hid::{
    decode_mouse_report, find_boot_keyboard, find_boot_mouse, EndpointInfo, BOOT_MOUSE_LAYOUT,
};
use sunlight_usb_mouse::xhci_event::{
    classify, event_data_length, halt_confirms, is_error_completion, pointer_transfer_matches,
    tagged_transfer_matches, transfer_length, Disposition, Outstanding, TransferTags,
};

const PAGE_SIZE: usize = 4096;
const DMA_PAGES: usize = 16;
const DEVICE_STRIDE: usize = 0x2800;
const TRB_COUNT: usize = 64;
const COMMAND_TRB_COUNT: usize = 128;
const EVENT_TRB_COUNT: usize = 64;

const DCBAA_OFF: usize = 0x0000;
const COMMAND_RING_OFF: usize = 0x0800;
const EVENT_RING_OFF: usize = 0x1000;
const ERST_OFF: usize = 0x1400;
const DEVICE0_OFF: usize = 0x1800;
const DEVICE_CONTEXT_OFF: usize = 0x0000;
const INPUT_CONTEXT_OFF: usize = 0x0800;
const EP0_RING_OFF: usize = 0x1100;
const INTERRUPT_RING_OFF: usize = 0x1500;
const DATA_OFF: usize = 0x2100;
const DATA_CAPACITY: usize = 256;
const BULK_IN_RING_OFF: usize = 0x1900;
const BULK_OUT_RING_OFF: usize = 0x1d00;
const BULK_DATA_OFF: usize = 0x2200;
const MOUSE_REPORT_LENGTH: usize = 4;

const USBCMD: usize = 0x00;
const USBSTS: usize = 0x04;
const PAGESIZE: usize = 0x08;
const CRCR: usize = 0x18;
const DCBAAP: usize = 0x30;
const CONFIG: usize = 0x38;
const PORTSC_BASE: usize = 0x400;
const PORT_STRIDE: usize = 0x10;

const CMD_RUN_STOP: u32 = 1 << 0;
const CMD_HCRST: u32 = 1 << 1;
const STS_HCH: u32 = 1 << 0;
const STS_CNR: u32 = 1 << 11;

const PORT_CCS: u32 = 1 << 0;
const PORT_CSC: u32 = 1 << 17;
const PORT_PED: u32 = 1 << 1;
const PORT_PR: u32 = 1 << 4;
const PORT_POWER: u32 = 1 << 9;
const PORT_SPEED_SHIFT: u32 = 10;
const PORT_WRITE_PRESERVE: u32 = PORT_POWER | (3 << 14) | (7 << 25);
const PORT_CHANGE_BITS: u32 =
    (1 << 17) | (1 << 18) | (1 << 19) | (1 << 20) | (1 << 21) | (1 << 22) | (1 << 23);

const TRB_TYPE_NORMAL: u32 = 1;
const TRB_TYPE_SETUP: u32 = 2;
const TRB_TYPE_DATA: u32 = 3;
const TRB_TYPE_STATUS: u32 = 4;
const TRB_TYPE_LINK: u32 = 6;
const TRB_TYPE_EVENT_DATA: u32 = 7;
const TRB_TYPE_ENABLE_SLOT: u32 = 9;
const TRB_TYPE_DISABLE_SLOT: u32 = 10;
const TRB_TYPE_ADDRESS_DEVICE: u32 = 11;
const TRB_TYPE_CONFIGURE_ENDPOINT: u32 = 12;
const TRB_TYPE_EVALUATE_CONTEXT: u32 = 13;
const TRB_TYPE_RESET_ENDPOINT: u32 = 14;
const TRB_TYPE_STOP_ENDPOINT: u32 = 15;
const TRB_TYPE_SET_DEQUEUE: u32 = 16;
const TRB_TYPE_COMMAND_COMPLETION: u32 = 33;

const COMPLETION_SUCCESS: u8 = 1;
const COMPLETION_STALL: u8 = 6;
const COMPLETION_SHORT_PACKET: u8 = 13;

const REQUEST_GET_DESCRIPTOR: u8 = 6;
const REQUEST_GET_PROTOCOL: u8 = 3;
const REQUEST_SET_CONFIGURATION: u8 = 9;
const REQUEST_SET_PROTOCOL: u8 = 11;
const DESCRIPTOR_DEVICE: u8 = 1;
const DESCRIPTOR_CONFIGURATION: u8 = 2;

const ENDPOINT_TYPE_INTERRUPT_IN: u32 = 7;

const SPIN_LIMIT: usize = 20_000_000;

#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct Trb {
    parameter: u64,
    status: u32,
    control: u32,
}

impl Trb {
    fn trb_type(self) -> u32 {
        (self.control >> 10) & 0x3f
    }

    fn completion_code(self) -> u8 {
        (self.status >> 24) as u8
    }
}

#[repr(C, align(16))]
struct ErstEntry {
    segment_base: u64,
    segment_size: u32,
    reserved: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NoController,
    MapFailed,
    DmaFailed,
    ControllerTimeout,
    UnsupportedPageSize,
    ScratchpadsRequired,
    NoConnectedPort,
    CommandFailed,
    TransferFailed,
    TransferStall,
    Storage(usb_msc::Error),
    InitialState,
    BadDescriptor,
    ProtocolMismatch,
    NoBootHid,
    DuplicateClass,
}

/// Relative mouse event shared with the PS/2 input path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MouseEvent {
    pub dx: i16,
    pub dy: i16,
    pub buttons: u8,
    pub wheel: i16,
}

impl MouseEvent {
    pub fn released() -> Self {
        Self {
            dx: 0,
            dy: 0,
            buttons: 0,
            wheel: 0,
        }
    }
}

struct ProducerRing {
    offset: usize,
    enqueue: usize,
    cycle: bool,
    count: usize,
    reused: bool,
}

impl ProducerRing {
    const fn new(offset: usize, count: usize) -> Self {
        Self {
            offset,
            enqueue: 0,
            cycle: true,
            count,
            reused: false,
        }
    }
}

#[cfg(feature = "usb_mouse_debug")]
macro_rules! trace {
    ($driver:expr, $stage:literal, $($details:tt)*) => {{
        use core::fmt::Write;
        let now = sunlight_ipc::monotonic_millis();
        {
            let mut line = sunlight_ipc::input_diag::Line::new();
            let _ = write!(line, concat!("[USB-HW-INPUT] time={} bar={:#x} port={} gen={} slot={} ", $stage, " "),
                now, $driver.bar_phys, $driver.device.port, $driver.device.generation, $driver.device.slot_id);
            let _ = writeln!(line, $($details)*);
            sunlight_ipc::input_diag::emit(sunlight_ipc::input_diag::Source::Usb, line.as_str());
        }
    }};
}

#[cfg(not(feature = "usb_mouse_debug"))]
macro_rules! trace {
    ($driver:expr, $stage:literal, $($details:tt)*) => {};
}

mod storage;
pub(crate) use storage::{runtime_supported, storage_device, storage_read, StorageDevice};
#[cfg(feature = "usb_write_test")]
pub(crate) use storage::storage_mutate;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Mouse,
    Keyboard,
    Storage,
}

struct Device {
    base: usize,
    port: u8,
    port_speed: u8,
    slot_id: u8,
    endpoint_id: u8,
    ep0_ring: ProducerRing,
    interrupt_ring: ProducerRing,
    bulk_in: ProducerRing,
    bulk_out: ProducerRing,
    storage: Option<usb_msc::Interface>,
    storage_state: Option<usb_msc::ReadOnlyState>,
    usb_id: u32,
    write_protected: Option<bool>,
    serial_number: Option<u64>,
    interrupt_trb: Option<u64>,
    interrupt_tag: Option<u64>,
    interrupt_reused: bool,
    completion: Option<Trb>,
    class: Option<Class>,
    generation: u64,
    interface: u8,
    leds: Option<u8>,
    led_failed: bool,
}

impl Device {
    const fn new(base: usize) -> Self {
        Self {
            base,
            port: 0,
            port_speed: 0,
            slot_id: 0,
            endpoint_id: 0,
            ep0_ring: ProducerRing::new(base + EP0_RING_OFF, TRB_COUNT),
            interrupt_ring: ProducerRing::new(base + INTERRUPT_RING_OFF, TRB_COUNT),
            bulk_in: ProducerRing::new(base + BULK_IN_RING_OFF, TRB_COUNT),
            bulk_out: ProducerRing::new(base + BULK_OUT_RING_OFF, TRB_COUNT),
            storage: None,
            storage_state: None,
            usb_id: 0,
            write_protected: None,
            serial_number: None,
            interrupt_trb: None,
            interrupt_tag: None,
            interrupt_reused: false,
            completion: None,
            class: None,
            generation: 0,
            interface: 0,
            leds: None,
            led_failed: false,
        }
    }

    fn receive_completion(&mut self, event: Trb) -> bool {
        if self.completion.is_some() {
            return false;
        }
        let Some(pointer) = self.interrupt_trb else {
            return false;
        };
        let tagged = self.interrupt_tag.is_some_and(|tag| {
            tagged_transfer_matches(
                event.control,
                event.parameter,
                self.slot_id,
                self.endpoint_id,
                tag,
            )
        });
        let error = !self.interrupt_reused
            && is_error_completion(event.status)
            && pointer_transfer_matches(
                event.control,
                event.parameter,
                self.slot_id,
                self.endpoint_id,
                &[pointer],
            );
        if tagged || error {
            self.completion = Some(event);
            #[cfg(feature = "usb_mouse_debug")]
            storage_log(format_args!(
                "[USB-HID-RX] time={} gen={} slot={} trb={:#x}",
                sunlight_ipc::monotonic_millis(),
                self.generation,
                self.slot_id,
                event.parameter
            ));
            return true;
        }
        false
    }
}

struct XhciMouse {
    mmio: *mut u8,
    bar_size: usize,
    operational: *mut u8,
    runtime: *mut u8,
    doorbells: *mut u8,
    dma: *mut u8,
    dma_phys: u64,
    context_size: usize,
    max_ports: u8,
    rejected_ports: [bool; 256],
    faulted: bool,
    device: Device,
    other: Device,
    third: Device,
    direct: bool,
    next_generation: u64,
    tags: TransferTags,
    replacement_rings: sunlight_usb_mouse::xhci_event::ReplacementRings,
    #[cfg(feature = "usb_retirement_test")]
    retired_sample: Option<(Trb, u64, u64)>,
    #[cfg(feature = "usb_wrap_test")]
    wrap: storage::WrapProbe,
    #[cfg(feature = "usb_short_test")]
    short: storage::ShortProbe,
    command_ring: ProducerRing,
    event_dequeue: usize,
    event_cycle: bool,
    #[cfg(feature = "usb_mouse_debug")]
    bar_phys: u64,
}

unsafe impl Send for XhciMouse {}

static mut DRIVER: MaybeUninit<XhciMouse> = MaybeUninit::uninit();
static mut DRIVER_READY: bool = false;

/// Initialize the controller. Root device binding is driven by poll().
pub fn init() -> Result<(), Error> {
    let controller = XhciMouse::initialize()?;
    unsafe {
        core::ptr::addr_of_mut!(DRIVER).write(MaybeUninit::new(controller));
        DRIVER_READY = true;
    }
    Ok(())
}

pub enum Poll {
    Attached,
    Detached(u64),
    Report(MouseEvent, u64),
    KeyboardAttached(u64),
    KeyboardDetached(u64),
    KeyboardReport(u64, sunlight_usb_mouse::keyboard::Keys),
    Idle,
}

#[cfg(feature = "usb_write_test")]
pub(crate) fn terminal_shutdown(outcome: &mut sunlight_usb_mouse::request_outcome::Outcome) {
    // Single service loop, after the authenticated unclean retirement. Stop
    // polling permanently, even if halt or reset cannot be confirmed.
    if !unsafe { DRIVER_READY } {
        return;
    }
    let driver = unsafe { &mut *addr_of_mut!(DRIVER).cast::<XhciMouse>() };
    if !driver.direct || !driver.faulted || driver.bar_size != 0x4000
        || driver.runtime != driver.mmio.wrapping_add(0x1000)
        || driver.operational != driver.mmio.wrapping_add(0x40)
    {
        return;
    }
    unsafe { DRIVER_READY = false };
    let result = sunlight_usb_mouse::terminal::prepare(driver, outcome);
    storage_log(format_args!(
        "[USB-TERM] result={result:?} outcome={} dma_settled={} pinned_pages={DMA_PAGES} fenced=true",
        outcome.label(), outcome.dma_settled()
    ));
}

#[cfg(feature = "usb_write_test")]
impl sunlight_usb_mouse::terminal::Controller for XhciMouse {
    fn read(&self, offset: usize) -> u32 {
        unsafe { read_volatile(self.mmio.add(offset).cast::<u32>()) }
    }

    fn command(&mut self, value: u32) {
        self.write_op32(USBCMD, value);
    }

    fn wait(&self, offset: usize, mask: u32, set: bool) -> bool {
        self.wait_op_bits_bounded(offset, mask, set, 128).is_ok()
    }

    fn fence(&mut self, verify_only: bool) -> bool {
        storage_log(format_args!(
            "[USB-TERM] verify={verify_only} USBCMD={:#x} USBSTS={:#x} IMAN={:#x}",
            self.read_op32(USBCMD), self.read_op32(USBSTS), self.read(0x1020)
        ));
        sunlight_ipc::usb_storage::terminal_pci_fence(verify_only)
    }
}

pub fn poll(accept_mouse: bool, accept_keyboard: bool) -> Poll {
    unsafe {
        if !DRIVER_READY {
            return Poll::Idle;
        }
        (&mut *core::ptr::addr_of_mut!(DRIVER))
            .assume_init_mut()
            .poll_device(accept_mouse, accept_keyboard)
    }
}

pub fn keyboard_leds(generation: u64, leds: u8) {
    // The main service loop is the only caller and owns the controller.
    if !unsafe { DRIVER_READY } {
        return;
    }
    let driver = unsafe { &mut *addr_of_mut!(DRIVER).cast::<XhciMouse>() };
    for _ in 0..if driver.direct { 2 } else { 1 } {
        if driver.device.generation == generation {
            break;
        }
        driver.rotate_devices();
    }
    if !driver.faulted
        && driver.device.class == Some(Class::Keyboard)
        && driver.device.generation == generation
        && !driver.device.led_failed
        && driver.device.leds != Some(leds)
    {
        match driver.set_keyboard_leds(leds) {
            Ok(()) => driver.device.leds = Some(leds),
            Err(_) => driver.device.led_failed = true,
        }
    }
}

#[cfg(feature = "usb_mouse_debug")]
pub fn trace_route(previous: u8, buttons: u8, delivered: bool, generation: u64) {
    use core::fmt::Write;
    let mut line = sunlight_ipc::input_diag::Line::new();
    let _ = writeln!(line, "[USB-HW-INPUT] time={} gen={} route previous={:#x} buttons={:#x} down={:#x} up={:#x} delivered={}",
        sunlight_ipc::monotonic_millis(), generation, previous, buttons,
        buttons & !previous, previous & !buttons, delivered);
    sunlight_ipc::input_diag::emit(sunlight_ipc::input_diag::Source::Usb, line.as_str());
}

impl XhciMouse {
    fn initialize() -> Result<Self, Error> {
        let (bar_phys, bar_size, direct) = syscall::xhci_info().ok_or(Error::NoController)?;
        let mmio = syscall::map_mmio(bar_phys, bar_size).ok_or(Error::MapFailed)?;
        let (dma, dma_phys) = syscall::dma_alloc(DMA_PAGES).ok_or(Error::DmaFailed)?;
        unsafe { core::ptr::write_bytes(dma, 0, DMA_PAGES * PAGE_SIZE) };

        let cap_length = unsafe { read_volatile(mmio) as usize };
        let hcsparams1 = unsafe { read_volatile(mmio.add(0x04).cast::<u32>()) };
        let hcsparams2 = unsafe { read_volatile(mmio.add(0x08).cast::<u32>()) };
        let hccparams1 = unsafe { read_volatile(mmio.add(0x10).cast::<u32>()) };
        let dboff = unsafe { read_volatile(mmio.add(0x14).cast::<u32>()) } as usize & !3;
        let rtsoff = unsafe { read_volatile(mmio.add(0x18).cast::<u32>()) } as usize & !0x1f;
        let ports = (hcsparams1 >> 24) as u8;
        if cap_length < 0x20
            || cap_length + PORTSC_BASE + usize::from(ports) * PORT_STRIDE > bar_size
            || rtsoff + 0x40 > bar_size
            || dboff + 16 > bar_size
        {
            return Err(Error::InitialState);
        }
        let operational = unsafe { mmio.add(cap_length) };
        let runtime = unsafe { mmio.add(rtsoff) };
        let doorbells = unsafe { mmio.add(dboff) };
        let context_size = if hccparams1 & (1 << 2) != 0 { 64 } else { 32 };

        let scratch_lo = (hcsparams2 >> 27) & 0x1f;
        let scratch_hi = (hcsparams2 >> 16) & 0x1f;
        if (scratch_hi << 5) | scratch_lo != 0 {
            return Err(Error::ScratchpadsRequired);
        }

        let mut driver = Self {
            mmio,
            bar_size,
            operational,
            runtime,
            doorbells,
            dma,
            dma_phys,
            context_size,
            max_ports: (hcsparams1 >> 24) as u8,
            rejected_ports: [false; 256],
            faulted: false,
            device: Device::new(DEVICE0_OFF),
            other: Device::new(DEVICE0_OFF + DEVICE_STRIDE),
            third: Device::new(DEVICE0_OFF + 2 * DEVICE_STRIDE),
            direct,
            next_generation: 0,
            tags: TransferTags::default(),
            replacement_rings: Default::default(),
            #[cfg(feature = "usb_retirement_test")]
            retired_sample: None,
            #[cfg(feature = "usb_wrap_test")]
            wrap: storage::WrapProbe::default(),
            #[cfg(feature = "usb_short_test")]
            short: storage::ShortProbe::default(),
            command_ring: ProducerRing::new(COMMAND_RING_OFF, COMMAND_TRB_COUNT),
            event_dequeue: 0,
            event_cycle: true,
            #[cfg(feature = "usb_mouse_debug")]
            bar_phys,
        };

        if direct {
            let status = driver.read_op32(USBSTS);
            let command = driver.read_op32(USBCMD);
            if status == u32::MAX
                || status & (STS_HCH | STS_CNR) != STS_HCH
                || command & (CMD_RUN_STOP | CMD_HCRST | (1 << 2)) != 0
            {
                return Err(Error::InitialState);
            }
        }
        driver.take_ownership(hccparams1)?;
        driver.reset_controller()?;
        if driver.read_op32(PAGESIZE) & 1 == 0 {
            return Err(Error::UnsupportedPageSize);
        }
        driver.setup_rings(hcsparams1)?;
        driver.start_controller()?;
        trace!(driver, "controller-ready", "ports={}", driver.max_ports);
        Ok(driver)
    }

    fn take_ownership(&mut self, hccparams1: u32) -> Result<(), Error> {
        let mut offset = ((hccparams1 >> 16) & 0xffff) as usize * 4;
        let mut hops = 0;
        while offset != 0 && hops < 64 {
            if offset + 8 > self.bar_size {
                return Err(Error::InitialState);
            }
            let header = unsafe { read_volatile(self.mmio.add(offset).cast::<u32>()) };
            if header == u32::MAX {
                return Err(Error::InitialState);
            }
            if header & 0xff == 1 {
                let legacy = unsafe { self.mmio.add(offset).cast::<u32>() };
                let mut value = unsafe { read_volatile(legacy) };
                value |= 1 << 24;
                // USBLEGSUP: request ownership for the operating-system driver.
                unsafe { write_volatile(legacy, value) };
                let mut spins = SPIN_LIMIT;
                while unsafe { read_volatile(legacy) } & (1 << 16) != 0 {
                    if spins == 0 {
                        return Err(Error::ControllerTimeout);
                    }
                    spins -= 1;
                    syscall::yield_now();
                }
                break;
            }
            let next = ((header >> 8) & 0xff) as usize * 4;
            if next == 0 {
                return Ok(());
            }
            offset += next;
            hops += 1;
        }
        if hops == 64 {
            return Err(Error::InitialState);
        }
        Ok(())
    }

    fn reset_controller(&mut self) -> Result<(), Error> {
        self.wait_op_bits(USBSTS, STS_CNR, false)?;
        let command = self.read_op32(USBCMD) & !(CMD_RUN_STOP | (1 << 2) | (1 << 3));
        // USBCMD.R/S: halt the controller before changing ring registers.
        self.write_op32(USBCMD, command);
        self.wait_op_bits(USBSTS, STS_HCH, true)?;
        // USBCMD.HCRST: restore the host controller to its reset state.
        self.write_op32(USBCMD, command | CMD_HCRST);
        self.wait_op_bits(USBCMD, CMD_HCRST, false)?;
        self.wait_op_bits(USBSTS, STS_CNR, false)
    }

    fn setup_rings(&mut self, hcsparams1: u32) -> Result<(), Error> {
        let max_slots = (hcsparams1 & 0xff).min(if self.direct { 3 } else { 2 });
        // DCBAA[0] is the scratchpad-array pointer and remains zero because
        // initialization rejected controllers that require scratchpads.
        unsafe { write_volatile(self.dma.add(DCBAA_OFF).cast::<u64>(), 0) };
        self.initialize_link(COMMAND_RING_OFF, COMMAND_TRB_COUNT);

        let erst = unsafe { &mut *self.dma.add(ERST_OFF).cast::<ErstEntry>() };
        erst.segment_base = self.phys(EVENT_RING_OFF);
        erst.segment_size = EVENT_TRB_COUNT as u32;
        erst.reserved = 0;

        // DCBAAP: publish the device-context base-address array to xHCI.
        self.write_op64(DCBAAP, self.phys(DCBAA_OFF));
        // CRCR: install the command ring and initial producer cycle state.
        self.write_op64(CRCR, self.phys(COMMAND_RING_OFF) | 1);
        // CONFIG.MaxSlotsEn: reserve only the supported root-device slots.
        self.write_op32(CONFIG, max_slots);

        let interrupter = unsafe { self.runtime.add(0x20) };
        // ERSTSZ: interrupter 0 uses one event-ring segment.
        unsafe { write_volatile(interrupter.add(0x08).cast::<u32>(), 1) };
        // ERSTBA: point interrupter 0 at the single ERST entry.
        unsafe { write_volatile(interrupter.add(0x10).cast::<u64>(), self.phys(ERST_OFF)) };
        // ERDP: set the initial event dequeue pointer and clear event-handler busy.
        unsafe {
            write_volatile(
                interrupter.add(0x18).cast::<u64>(),
                self.phys(EVENT_RING_OFF) | (1 << 3),
            )
        };
        Ok(())
    }

    fn start_controller(&mut self) -> Result<(), Error> {
        // USBSTS: acknowledge stale write-one-to-clear status before run.
        self.write_op32(USBSTS, 0x171c);
        // USBCMD.R/S: start command, event, and transfer-ring processing.
        self.write_op32(USBCMD, self.read_op32(USBCMD) | CMD_RUN_STOP);
        self.wait_op_bits(USBSTS, STS_HCH, false)
    }

    fn port_offset(port: u8) -> usize {
        PORTSC_BASE + (port as usize - 1) * PORT_STRIDE
    }

    fn reset_port(&mut self, port: u8) -> Result<(), Error> {
        let offset = Self::port_offset(port);
        let status = self.read_op32(offset);
        self.write_op32(offset, (status & PORT_WRITE_PRESERVE) | PORT_PR);
        let deadline = sunlight_ipc::monotonic_millis().saturating_add(1000);
        loop {
            let current = self.read_op32(offset);
            if current & PORT_CCS == 0 || sunlight_ipc::monotonic_millis() >= deadline {
                return Err(Error::NoConnectedPort);
            }
            if current & PORT_PR == 0 && current & PORT_PED != 0 {
                self.device.port = port;
                self.device.port_speed = ((current >> PORT_SPEED_SHIFT) & 0x0f) as u8;
                self.write_op32(offset, (current & PORT_WRITE_PRESERVE) | PORT_CHANGE_BITS);
                return Ok(());
            }
            syscall::yield_now();
        }
    }

    fn release_slot(&mut self) -> Result<(), Error> {
        let mut cleared = Device::new(self.device.base);
        if self.device.slot_id != 0 {
            for endpoint in 1..=31usize {
                let address = self.device.base + DEVICE_CONTEXT_OFF + endpoint * self.context_size;
                let state = unsafe { read_volatile(self.dma.add(address).cast::<u32>()) } & 7;
                let operation = match state {
                    0 | 3 => continue,
                    1 => TRB_TYPE_STOP_ENDPOINT,
                    2 => TRB_TYPE_RESET_ENDPOINT,
                    _ => return Err(Error::TransferFailed),
                };
                self.command(Trb {
                    parameter: 0,
                    status: 0,
                    control: (operation << 10) | ((endpoint as u32) << 16)
                        | (u32::from(self.device.slot_id) << 24),
                })?;
                trace!(self, "retire-endpoint", "ep={} settled", endpoint);
            }
            let result = self.command(Trb {
                parameter: 0,
                status: 0,
                control: (TRB_TYPE_DISABLE_SLOT << 10) | ((self.device.slot_id as u32) << 24),
            });
            trace!(
                self,
                "disable-slot",
                "result={:?}",
                result.as_ref().map(|_| ())
            );
            result?;
            let Some(bank) = self.replacement_rings.allocate_binding() else {
                storage_log(format_args!("[USB-R3] retirement ring budget exhausted; controller fenced"));
                return Err(Error::DmaFailed);
            };
            cleared.ep0_ring.offset = bank;
            cleared.interrupt_ring.offset = bank + 0x400;
            cleared.bulk_in.offset = bank + 0x800;
            cleared.bulk_out.offset = bank + 0xc00;
        } else {
            cleared.ep0_ring.offset = self.device.ep0_ring.offset;
            cleared.interrupt_ring.offset = self.device.interrupt_ring.offset;
            cleared.bulk_in.offset = self.device.bulk_in.offset;
            cleared.bulk_out.offset = self.device.bulk_out.offset;
        }
        // Only recycle endpoint memory after the controller has disabled the slot.
        // Drain old events before the same slot number or TRB address can be reused.
        for _ in 0..EVENT_TRB_COUNT {
            if self.pop_event().is_none() {
                break;
            }
        }
        if self.device.slot_id != 0 {
            unsafe {
                write_volatile(
                    self.dma
                        .add(DCBAA_OFF + usize::from(self.device.slot_id) * 8)
                        .cast::<u64>(),
                    0,
                );
            }
        }
        cleared.generation = self.device.generation;
        cleared.port = self.device.port;
        self.device = cleared;
        Ok(())
    }

    fn clear_device_dma(&self) {
        unsafe {
            core::ptr::write_bytes(
                self.dma.add(self.device.base + DEVICE_CONTEXT_OFF),
                0,
                DEVICE_STRIDE,
            );
        }
        self.initialize_link(self.device.ep0_ring.offset, TRB_COUNT);
        self.initialize_link(self.device.interrupt_ring.offset, TRB_COUNT);
        self.initialize_link(self.device.bulk_in.offset, TRB_COUNT);
        self.initialize_link(self.device.bulk_out.offset, TRB_COUNT);
    }

    fn rotate_devices(&mut self) {
        core::mem::swap(&mut self.device, &mut self.other);
        if self.direct {
            core::mem::swap(&mut self.other, &mut self.third);
        }
    }

    fn poll_device(&mut self, accept_mouse: bool, accept_keyboard: bool) -> Poll {
        // A bounded pass preserves the other device's pending interrupt
        // completion while commands or EP0 requests run on this device.
        for _ in 0..EVENT_TRB_COUNT {
            if self.pop_event().is_none() {
                break;
            }
        }
        let slots = if self.direct { 3 } else { 2 };
        for _ in 0..slots {
            self.rotate_devices();
            if let Some(class) = self.device.class {
                let status = self.read_op32(Self::port_offset(self.device.port));
                if !self.faulted && status & (PORT_CCS | PORT_PED | PORT_CSC) == PORT_CCS | PORT_PED
                {
                    if class == Class::Storage
                        || (class == Class::Keyboard && !accept_keyboard)
                        || (class == Class::Mouse && !accept_mouse)
                    {
                        continue;
                    }
                    let report = self.poll_once();
                    if !self.faulted {
                        if !matches!(report, Poll::Idle) {
                            return report;
                        }
                        continue;
                    }
                }
                trace!(
                    self,
                    "detach",
                    "portsc={:#x} faulted={}",
                    status,
                    self.faulted
                );
                let generation = self.device.generation;
                self.device.class = None;
                if !self.faulted {
                    self.faulted = self.release_slot().is_err();
                    self.rejected_ports.fill(false);
                }
                return match class {
                    Class::Mouse => Poll::Detached(generation),
                    Class::Keyboard => Poll::KeyboardDetached(generation),
                    Class::Storage => {
                        storage_log(format_args!(
                            "[USB-MSC-R3] removed generation={generation} faulted={}",
                            self.faulted
                        ));
                        Poll::Idle
                    }
                };
            }
        }
        if self.faulted {
            return Poll::Idle;
        }

        for _ in 0..slots - 1 {
            if self.device.class.is_none() {
                break;
            }
            self.rotate_devices();
        }
        if self.device.class.is_some() {
            return Poll::Idle;
        }
        for port in 1..=self.max_ports {
            if [&self.other, &self.third]
                .iter()
                .any(|device| device.class.is_some() && device.port == port)
            {
                continue;
            }
            let offset = Self::port_offset(port);
            let status = self.read_op32(offset);
            if status & PORT_CSC != 0 {
                self.write_op32(offset, (status & PORT_WRITE_PRESERVE) | PORT_CSC);
            }
            if status & PORT_CSC != 0 || status & PORT_CCS == 0 {
                self.rejected_ports[usize::from(port)] = false;
            }
            if status & PORT_CCS == 0 || self.rejected_ports[usize::from(port)] {
                continue;
            }

            let Some(generation) = self.next_generation.checked_add(1) else {
                self.faulted = true;
                return Poll::Idle;
            };
            self.next_generation = generation;
            self.device.generation = generation;
            self.device.port = port;
            trace!(
                self,
                "candidate",
                "candidate_port={} portsc={:#x}",
                port,
                status
            );
            self.clear_device_dma();
            let result = self.reset_port(port).and_then(|_| self.enumerate_device());
            match result {
                Ok(Class::Mouse) => return Poll::Attached,
                Ok(Class::Keyboard) => return Poll::KeyboardAttached(self.device.generation),
                Ok(Class::Storage) => return Poll::Idle,
                Err(Error::Storage(error)) => storage_log(format_args!(
                    "[USB-MSC-R3] error port={port} generation={} error={error:?}",
                    self.device.generation
                )),
                Err(error) => crate::diagnose_error(error, port),
            }
            self.rejected_ports[usize::from(port)] = true;
            if self.faulted || self.release_slot().is_err() {
                self.faulted = true;
                break;
            }
        }
        Poll::Idle
    }

    fn enumerate_device(&mut self) -> Result<Class, Error> {
        trace!(self, "reset-complete", "speed={}", self.device.port_speed);
        let completion = self.command(Trb {
            parameter: 0,
            status: 0,
            control: TRB_TYPE_ENABLE_SLOT << 10,
        })?;
        self.device.slot_id = (completion.control >> 24) as u8;
        if self.device.slot_id == 0 {
            return Err(Error::CommandFailed);
        }
        unsafe {
            write_volatile(
                self.dma
                    .add(DCBAA_OFF + self.device.slot_id as usize * 8)
                    .cast::<u64>(),
                self.phys(self.device.base + DEVICE_CONTEXT_OFF),
            );
        }

        self.prepare_address_context();
        self.command(Trb {
            parameter: self.phys(self.device.base + INPUT_CONTEXT_OFF),
            status: 0,
            control: (TRB_TYPE_ADDRESS_DEVICE << 10) | ((self.device.slot_id as u32) << 24),
        })?;

        trace!(
            self,
            "addressed",
            "portsc={:#x}",
            self.read_op32(Self::port_offset(self.device.port))
        );
        let superspeed = self.device.port_speed >= 4;
        let device_length = self.control_in(
            0x80,
            REQUEST_GET_DESCRIPTOR,
            (DESCRIPTOR_DEVICE as u16) << 8,
            0,
            8,
        )?;
        if device_length != 8 || self.data()[1] != DESCRIPTOR_DEVICE {
            return Err(Error::BadDescriptor);
        }
        let max_packet = self.data()[7];
        match self.device.port_speed {
            1 if matches!(max_packet, 8 | 16 | 32 | 64) => {
                if max_packet != 8 {
                    self.zero_input_context();
                    // Update only the EP0 context, retaining its current dequeue pointer.
                    let context = unsafe {
                        self.dma
                            .add(self.device.base + DEVICE_CONTEXT_OFF + self.context_size)
                    };
                    for word in 0..self.context_size / 4 {
                        let value = unsafe { read_volatile(context.cast::<u32>().add(word)) };
                        self.input_write(2, word, value);
                    }
                    let word = unsafe { read_volatile(context.cast::<u32>().add(1)) };
                    self.input_write(2, 1, (word & 0xffff) | (u32::from(max_packet) << 16));
                    self.input_write(0, 1, 1 << 1);
                    self.command(Trb {
                        parameter: self.phys(self.device.base + INPUT_CONTEXT_OFF),
                        status: 0,
                        control: (TRB_TYPE_EVALUATE_CONTEXT << 10)
                            | ((self.device.slot_id as u32) << 24),
                    })?;
                }
            }
            2 if max_packet == 8 => {}
            3 if max_packet == 64 => {}
            _ if superspeed && max_packet == 9 => {}
            _ => return Err(Error::BadDescriptor),
        }

        let header_length = self.control_in(
            0x80,
            REQUEST_GET_DESCRIPTOR,
            (DESCRIPTOR_CONFIGURATION as u16) << 8,
            0,
            9,
        )?;
        if header_length < 9 || self.data()[1] != DESCRIPTOR_CONFIGURATION {
            return Err(Error::BadDescriptor);
        }
        let total_length = u16::from_le_bytes([self.data()[2], self.data()[3]]) as usize;
        if total_length < 9 || total_length > DATA_CAPACITY {
            return Err(Error::BadDescriptor);
        }
        let config_length = self.control_in(
            0x80,
            REQUEST_GET_DESCRIPTOR,
            (DESCRIPTOR_CONFIGURATION as u16) << 8,
            0,
            total_length as u16,
        )?;
        let data = &self.data()[..config_length];
        let binding = find_boot_mouse(data)
            .map(|binding| (Class::Mouse, binding))
            .or_else(|| find_boot_keyboard(data).map(|binding| (Class::Keyboard, binding)));
        let Some((class, (configuration, interface, endpoint))) = binding else {
            if self.direct && storage::has_interface(data) {
                let interface = usb_msc::interface(data).map_err(Error::Storage)?;
                self.enumerate_storage(interface)?;
                return Ok(Class::Storage);
            }
            return Err(Error::NoBootHid);
        };
        if self.other.class == Some(class) || self.third.class == Some(class) {
            return Err(Error::DuplicateClass);
        }

        self.device.interface = interface;
        trace!(
            self,
            "interface",
            "config={} if={} ep={:#x} mps={} interval={}",
            configuration,
            interface,
            endpoint.address,
            endpoint.max_packet,
            endpoint.interval
        );
        self.control_no_data(0x00, REQUEST_SET_CONFIGURATION, configuration as u16, 0)?;
        self.prepare_interrupt_context(endpoint, class);
        self.command(Trb {
            parameter: self.phys(self.device.base + INPUT_CONTEXT_OFF),
            status: 0,
            control: (TRB_TYPE_CONFIGURE_ENDPOINT << 10) | ((self.device.slot_id as u32) << 24),
        })?;
        self.control_no_data(0x21, REQUEST_SET_PROTOCOL, 0, interface as u16)?;
        let protocol_length =
            self.control_in(0xa1, REQUEST_GET_PROTOCOL, 0, interface as u16, 1)?;
        if protocol_length != 1 || self.data()[0] != 0 {
            return Err(Error::ProtocolMismatch);
        }
        trace!(self, "bound", "protocol=boot if={}", interface);
        self.device.class = Some(class);
        self.submit_interrupt();
        Ok(class)
    }

    fn prepare_address_context(&mut self) {
        self.zero_input_context();
        self.input_write(0, 1, (1 << 0) | (1 << 1));
        let route_speed_entries = ((self.device.port_speed as u32) << 20) | (1 << 27);
        self.input_write(1, 0, route_speed_entries);
        self.input_write(1, 1, (self.device.port as u32) << 16);

        let max_packet = match self.device.port_speed {
            4.. => 512, // SuperSpeed
            3 => 64,    // high speed
            _ => 8,     // low/full speed default before the first 8-byte descriptor
        };
        self.input_write(2, 1, (3 << 1) | (4 << 3) | ((max_packet as u32) << 16));
        self.input_write(2, 2, self.phys(self.device.ep0_ring.offset) as u32 | 1);
        self.input_write(
            2,
            3,
            (self.phys(self.device.ep0_ring.offset) >> 32) as u32,
        );
        self.input_write(2, 4, 8);
    }

    fn prepare_interrupt_context(&mut self, endpoint: EndpointInfo, class: Class) {
        self.zero_input_context();
        self.device.endpoint_id = ((endpoint.address & 0x0f) * 2) + 1;
        self.input_write(0, 1, (1 << 0) | (1 << self.device.endpoint_id));
        for word in 0..4 {
            let value = unsafe {
                read_volatile(
                    self.dma
                        .add(self.device.base + DEVICE_CONTEXT_OFF)
                        .cast::<u32>()
                        .add(word),
                )
            };
            self.input_write(1, word, value);
        }
        self.input_write(
            1,
            0,
            ((self.device.port_speed as u32) << 20) | ((self.device.endpoint_id as u32) << 27),
        );

        let interval = self.xhci_interval(endpoint.interval);
        let ctx = 1 + self.device.endpoint_id as usize;
        self.input_write(ctx, 0, (interval as u32) << 16);
        self.input_write(
            ctx,
            1,
            (3 << 1) | (ENDPOINT_TYPE_INTERRUPT_IN << 3) | ((endpoint.max_packet as u32) << 16),
        );
        self.input_write(
            ctx,
            2,
            self.phys(self.device.interrupt_ring.offset) as u32 | 1,
        );
        self.input_write(
            ctx,
            3,
            (self.phys(self.device.interrupt_ring.offset) >> 32) as u32,
        );
        let average = match class {
            Class::Mouse => MOUSE_REPORT_LENGTH as u32,
            Class::Keyboard => 8,
            Class::Storage => unreachable!(),
        };
        self.input_write(ctx, 4, average | ((endpoint.max_packet as u32) << 16));
    }

    fn xhci_interval(&self, usb_interval: u8) -> u8 {
        if self.device.port_speed >= 3 {
            usb_interval.saturating_sub(1).min(15)
        } else {
            let mut value = usb_interval.max(1) as u16 * 8;
            let mut exponent = 0;
            while value > 1 && exponent < 15 {
                value >>= 1;
                exponent += 1;
            }
            exponent
        }
    }

    fn control_in(
        &mut self,
        request_type: u8,
        request: u8,
        value: u16,
        index: u16,
        length: u16,
    ) -> Result<usize, Error> {
        let setup = (request_type as u64)
            | ((request as u64) << 8)
            | ((value as u64) << 16)
            | ((index as u64) << 32)
            | ((length as u64) << 48);
        unsafe {
            core::ptr::write_bytes(self.dma.add(self.device.base + DATA_OFF), 0, DATA_CAPACITY)
        };
        let tag = self.next_tag()?;
        let pointer = self
            .push_ep0_td(&[
                Trb {
                    parameter: setup,
                    status: 8,
                    control: (TRB_TYPE_SETUP << 10) | (1 << 4) | (3 << 16) | (1 << 6),
                },
                Trb {
                    parameter: self.phys(self.device.base + DATA_OFF),
                    status: length as u32,
                    control: (TRB_TYPE_DATA << 10) | (1 << 4) | (1 << 16),
                },
                Trb {
                    parameter: 0,
                    status: 0,
                    control: (TRB_TYPE_STATUS << 10) | (1 << 4),
                },
                Self::event_data(tag),
            ])
            .ok_or(Error::TransferFailed)?;
        self.ring_doorbell(self.device.slot_id, 1);
        let event = self.wait_tagged(
            1,
            tag,
            &[pointer, pointer + 16, pointer + 32],
            self.device.ep0_ring.reused,
        )?;
        let actual = event_data_length(event.status);
        (actual <= length as usize)
            .then_some(actual)
            .ok_or(Error::TransferFailed)
    }

    fn control_no_data(
        &mut self,
        request_type: u8,
        request: u8,
        value: u16,
        index: u16,
    ) -> Result<(), Error> {
        let setup = (request_type as u64)
            | ((request as u64) << 8)
            | ((value as u64) << 16)
            | ((index as u64) << 32);
        let tag = self.next_tag()?;
        let pointer = self
            .push_ep0_td(&[
                Trb {
                    parameter: setup,
                    status: 8,
                    control: (TRB_TYPE_SETUP << 10) | (1 << 4) | (1 << 6),
                },
                Trb {
                    parameter: 0,
                    status: 0,
                    control: (TRB_TYPE_STATUS << 10) | (1 << 4) | (1 << 16),
                },
                Self::event_data(tag),
            ])
            .ok_or(Error::TransferFailed)?;
        self.ring_doorbell(self.device.slot_id, 1);
        self.wait_tagged(
            1,
            tag,
            &[pointer, pointer + 16],
            self.device.ep0_ring.reused,
        )
        .map(|_| ())
    }

    fn set_keyboard_leds(&mut self, leds: u8) -> Result<(), Error> {
        let setup = 0x0001_0000_0200_0921 | ((self.device.interface as u64) << 32);
        let tag = self.next_tag()?;
        let pointer = self
            .push_ep0_td(&[
                Trb {
                    parameter: setup,
                    status: 8,
                    control: (TRB_TYPE_SETUP << 10) | (1 << 4) | (2 << 16) | (1 << 6),
                },
                Trb {
                    parameter: u64::from(leds),
                    status: 1,
                    control: (TRB_TYPE_DATA << 10) | (1 << 4) | (1 << 6),
                },
                Trb {
                    parameter: 0,
                    status: 0,
                    control: (TRB_TYPE_STATUS << 10) | (1 << 4) | (1 << 16),
                },
                Self::event_data(tag),
            ])
            .ok_or(Error::TransferFailed)?;
        self.ring_doorbell(self.device.slot_id, 1);
        self.wait_tagged(
            1,
            tag,
            &[pointer, pointer + 16, pointer + 32],
            self.device.ep0_ring.reused,
        )
        .map(|_| ())
    }

    fn poll_once(&mut self) -> Poll {
        let Some(event) = self.device.completion.take() else {
            return Poll::Idle;
        };
        self.device.interrupt_trb = None;
        self.device.interrupt_tag = None;
        let completion = event.completion_code();
        let requested = self.report_length();
        let length = if event.control & sunlight_usb_mouse::xhci_event::EVENT_DATA_FLAG != 0 {
            Some(event_data_length(event.status))
        } else {
            transfer_length(requested, event.status)
        };
        if self.device.class == Some(Class::Mouse) {
            trace!(
                self,
                "completion",
                "if={} ep={:#x} cc={} expected={} residual={} actual={:?}",
                self.device.interface,
                0x80 | (self.device.endpoint_id >> 1),
                completion,
                requested,
                event.status & 0x00ff_ffff,
                length
            );
        }
        if !matches!(completion, COMPLETION_SUCCESS | COMPLETION_SHORT_PACKET) {
            crate::diagnose_error(Error::TransferFailed, self.device.port);
            self.faulted = self.recover_interrupt_endpoint().is_err();
            return Poll::Idle;
        }
        let length = length.unwrap_or(0);
        let mut report = [0; 8];
        for (offset, byte) in report[..length].iter_mut().enumerate() {
            *byte = unsafe { read_volatile(self.dma.add(self.device.base + DATA_OFF + offset)) };
        }
        self.submit_interrupt();
        if self.device.class == Some(Class::Keyboard) {
            return sunlight_usb_mouse::keyboard::decode(&report[..length])
                .map_or(Poll::Idle, |keys| {
                    Poll::KeyboardReport(self.device.generation, keys)
                });
        }

        let Some(decoded) = decode_mouse_report(&report[..length], &BOOT_MOUSE_LAYOUT) else {
            return Poll::Idle;
        };
        trace!(
            self,
            "report",
            "if={} ep={:#x} bytes={:02x?} buttons={:#x} emit_dx={} emit_dy={}",
            self.device.interface,
            0x80 | (self.device.endpoint_id >> 1),
            &report[..length],
            decoded.buttons & 7,
            decoded.dx,
            decoded.dy
        );
        Poll::Report(
            MouseEvent {
                buttons: decoded.buttons & 7,
                dx: decoded.dx,
                dy: decoded.dy,
                wheel: decoded.wheel.unwrap_or(0),
            },
            self.device.generation,
        )
    }

    fn report_length(&self) -> usize {
        match self.device.class {
            Some(Class::Keyboard) => 8,
            _ => MOUSE_REPORT_LENGTH,
        }
    }

    fn submit_interrupt(&mut self) {
        if self.device.interrupt_trb.is_some() {
            return;
        }
        unsafe {
            core::ptr::write_bytes(
                self.dma.add(self.device.base + DATA_OFF),
                0,
                self.report_length(),
            )
        };
        let Some(tag) = self.next_tag().ok() else {
            self.faulted = true;
            return;
        };
        let data = self.phys(self.device.base + DATA_OFF);
        let length = self.report_length() as u32;
        let Some(pointer) = Self::push_trbs(
            self.dma,
            self.dma_phys,
            &mut self.device.interrupt_ring,
            &[
                Trb {
                    parameter: data,
                    status: length,
                    control: (TRB_TYPE_NORMAL << 10) | (1 << 4),
                },
                Self::event_data(tag),
            ],
        ) else {
            self.faulted = true;
            return;
        };
        self.device.interrupt_trb = Some(pointer);
        self.device.interrupt_tag = Some(tag);
        self.device.interrupt_reused = self.device.interrupt_ring.reused;
        self.ring_doorbell(self.device.slot_id, self.device.endpoint_id);
    }

    fn recover_interrupt_endpoint(&mut self) -> Result<(), Error> {
        self.command(Trb {
            parameter: 0,
            status: 0,
            control: (TRB_TYPE_RESET_ENDPOINT << 10)
                | ((self.device.endpoint_id as u32) << 16)
                | ((self.device.slot_id as u32) << 24),
        })?;
        self.device.interrupt_ring.enqueue = 0;
        self.device.interrupt_ring.cycle = true;
        // Rewinding to the first entry reuses addresses from this ring's
        // first pass. Keep them marked so an address-only error completion is
        // never accepted as belonging to the new pass.
        self.device.interrupt_ring.reused = true;
        unsafe {
            core::ptr::write_bytes(
                self.dma.add(self.device.interrupt_ring.offset),
                0,
                TRB_COUNT * core::mem::size_of::<Trb>(),
            )
        };
        self.initialize_link(self.device.interrupt_ring.offset, TRB_COUNT);
        self.command(Trb {
            parameter: self.phys(self.device.interrupt_ring.offset) | 1,
            status: 0,
            control: (TRB_TYPE_SET_DEQUEUE << 10)
                | ((self.device.endpoint_id as u32) << 16)
                | ((self.device.slot_id as u32) << 24),
        })?;
        self.submit_interrupt();
        Ok(())
    }

    fn command(&mut self, trb: Trb) -> Result<Trb, Error> {
        if self.command_ring.reused {
            storage_log(format_args!(
                "[USB-R3] command ring exhausted; controller fenced"
            ));
            self.faulted = true;
            return Err(Error::ControllerTimeout);
        }
        let Some(pointer) = Self::push_trbs(
            self.dma,
            self.dma_phys,
            &mut self.command_ring,
            &[trb],
        ) else {
            self.faulted = true;
            return Err(Error::ControllerTimeout);
        };
        self.ring_doorbell(0, 0);
        let deadline = sunlight_ipc::monotonic_millis().saturating_add(1000);
        while sunlight_ipc::monotonic_millis() < deadline {
            if let Some(event) = self.pop_event() {
                if event.trb_type() == TRB_TYPE_COMMAND_COMPLETION && event.parameter == pointer
                    && (trb.trb_type() == TRB_TYPE_ENABLE_SLOT || event.control >> 24 == trb.control >> 24) {
                    return if event.completion_code() == COMPLETION_SUCCESS {
                        Ok(event)
                    } else {
                        Err(Error::CommandFailed)
                    };
                }
            }
            syscall::yield_now();
        }
        self.faulted = true;
        Err(Error::ControllerTimeout)
    }

    fn wait_tagged(
        &mut self,
        endpoint: u8,
        tag: u64,
        addresses: &[u64],
        reused: bool,
    ) -> Result<Trb, Error> {
        let cycle = self.trb_cycle(addresses[0]);
        let deadline = sunlight_ipc::monotonic_millis().saturating_add(1000);
        while sunlight_ipc::monotonic_millis() < deadline {
            if let Some(event) = self.pop_event() {
                let td = Outstanding {
                    slot: self.device.slot_id,
                    endpoint,
                    tag,
                    addresses,
                    addresses_reused: reused,
                };
                match self.correlate(event, &td, cycle) {
                    Disposition::Complete { .. } => return Ok(event),
                    Disposition::Failed { code: COMPLETION_STALL } => return Err(Error::TransferStall),
                    Disposition::Failed { .. } => return Err(Error::TransferFailed),
                    Disposition::Fence | Disposition::Unconfirmed { .. } => {
                        storage_log(format_args!(
                            "[USB-R3] ambiguous pointer completion after ring reuse; controller fenced ep={endpoint} tag={tag:#x}"
                        ));
                        self.faulted = true;
                        return Err(Error::TransferFailed);
                    }
                    Disposition::Ignore => {}
                }
            }
            syscall::yield_now();
        }
        self.faulted = true;
        Err(Error::ControllerTimeout)
    }

    /// Producer cycle with which the TRB at `address` was published.
    fn trb_cycle(&self, address: u64) -> bool {
        let offset = (address - self.dma_phys) as usize;
        let control = unsafe {
            read_volatile(addr_of!((*self.dma.add(offset).cast::<Trb>()).control))
        };
        control & 1 != 0
    }

    /// Correlate a Transfer Event with the outstanding TD. A pointer-only
    /// error at a reused address is attributed only when the output endpoint
    /// context, written by the controller when it halted the endpoint,
    /// confirms the halt on this TD's TRBs in this pass.
    fn correlate(&self, event: Trb, td: &Outstanding<'_>, cycle: bool) -> Disposition {
        let disposition = classify(event.control, event.parameter, event.status, td);
        let Disposition::Unconfirmed { code } = disposition else {
            return disposition;
        };
        let context =
            self.device.base + DEVICE_CONTEXT_OFF + usize::from(td.endpoint) * self.context_size;
        // QEMU 11.1.4 writes the Transfer Event before the Halted context
        // (xhci_xfer_report, then xhci_stall_ep); allow a bounded interval.
        let deadline = sunlight_ipc::monotonic_millis().saturating_add(50);
        let (state, dequeue, confirmed) = loop {
            compiler_fence(Ordering::Acquire);
            let (state, dequeue) = unsafe {
                (
                    read_volatile(self.dma.add(context).cast::<u32>()),
                    read_volatile(self.dma.add(context + 8).cast::<u64>()),
                )
            };
            let confirmed = halt_confirms(state, dequeue, td, cycle);
            if confirmed || sunlight_ipc::monotonic_millis() >= deadline {
                break (state, dequeue, confirmed);
            }
            syscall::yield_now();
        };
        #[cfg(feature = "usb_wrap_test")]
        storage_log(format_args!(
            "[USB-09F] pointer-error ep={} event_ptr={:#x} cc={code} state={} dequeue={dequeue:#x} cycle={} confirmed={confirmed}",
            td.endpoint, event.parameter, state & 7, u8::from(cycle)
        ));
        #[cfg(not(feature = "usb_wrap_test"))]
        let _ = (state, dequeue);
        if confirmed {
            Disposition::Failed { code }
        } else {
            Disposition::Fence
        }
    }

    fn next_tag(&mut self) -> Result<u64, Error> {
        self.tags.next().ok_or_else(|| {
            self.faulted = true;
            Error::TransferFailed
        })
    }

    fn event_data(tag: u64) -> Trb {
        Trb {
            parameter: tag,
            status: 0,
            control: (TRB_TYPE_EVENT_DATA << 10) | (1 << 5),
        }
    }

    fn pop_event(&mut self) -> Option<Trb> {
        let pointer = unsafe {
            self.dma
                .add(EVENT_RING_OFF + self.event_dequeue * core::mem::size_of::<Trb>())
                .cast::<Trb>()
        };
        let control = unsafe { read_volatile(addr_of!((*pointer).control)) };
        if control & 1 != self.event_cycle as u32 {
            return None;
        }
        // On this cache-coherent x86 path the cycle bit publishes the preceding
        // event fields and DMA payload. Sample it before either is consumed.
        compiler_fence(Ordering::Acquire);
        let event = unsafe {
            Trb {
                control,
                parameter: read_volatile(addr_of!((*pointer).parameter)),
                status: read_volatile(addr_of!((*pointer).status)),
            }
        };
        self.event_dequeue += 1;
        if self.event_dequeue == EVENT_TRB_COUNT {
            self.event_dequeue = 0;
            self.event_cycle = !self.event_cycle;
        }
        let interrupter = unsafe { self.runtime.add(0x20) };
        // ERDP: return the consumed event to the controller and clear EHB.
        unsafe {
            write_volatile(
                interrupter.add(0x18).cast::<u64>(),
                self.phys(EVENT_RING_OFF + self.event_dequeue * core::mem::size_of::<Trb>())
                    | (1 << 3),
            )
        };
        if !self.device.receive_completion(event) && !self.other.receive_completion(event) {
            self.third.receive_completion(event);
        }
        Some(event)
    }

    fn push_ep0_td(&mut self, trbs: &[Trb]) -> Option<u64> {
        Self::push_trbs(
            self.dma,
            self.dma_phys,
            &mut self.device.ep0_ring,
            trbs,
        )
    }

    fn push_trbs(
        dma: *mut u8,
        dma_phys: u64,
        ring: &mut ProducerRing,
        trbs: &[Trb],
    ) -> Option<u64> {
        let usable = ring.count.checked_sub(1)?;
        if trbs.is_empty() || trbs.len() > usable {
            return None;
        }
        if ring.enqueue.checked_add(trbs.len())? > usable {
            Self::publish_link(dma, dma_phys, ring, ring.enqueue);
            ring.enqueue = 0;
            ring.cycle = !ring.cycle;
            ring.reused = true;
        }
        let start = ring.enqueue;
        for trb in trbs {
            let mut published = *trb;
            if ring.cycle {
                published.control |= 1;
            } else {
                published.control &= !1;
            }
            let offset = ring.offset + ring.enqueue * core::mem::size_of::<Trb>();
            let pointer = unsafe { dma.add(offset).cast::<Trb>() };
            unsafe { Self::publish_trb(pointer, published) };
            ring.enqueue += 1;
        }
        if ring.enqueue == usable {
            Self::publish_link(dma, dma_phys, ring, usable);
            ring.enqueue = 0;
            ring.cycle = !ring.cycle;
            ring.reused = true;
        }
        Some(dma_phys + (ring.offset + start * core::mem::size_of::<Trb>()) as u64)
    }

    fn publish_link(dma: *mut u8, dma_phys: u64, ring: &ProducerRing, index: usize) {
        let link = Trb {
            parameter: dma_phys + ring.offset as u64,
            status: 0,
            control: (TRB_TYPE_LINK << 10) | (1 << 1) | ring.cycle as u32,
        };
        let pointer = unsafe {
            dma.add(ring.offset + index * core::mem::size_of::<Trb>())
                .cast::<Trb>()
        };
        unsafe { Self::publish_trb(pointer, link) };
    }

    unsafe fn publish_trb(pointer: *mut Trb, trb: Trb) {
        write_volatile(addr_of_mut!((*pointer).parameter), trb.parameter);
        write_volatile(addr_of_mut!((*pointer).status), trb.status);
        compiler_fence(Ordering::Release);
        write_volatile(addr_of_mut!((*pointer).control), trb.control);
    }

    fn initialize_link(&self, offset: usize, count: usize) {
        let link = Trb {
            parameter: self.phys(offset),
            status: 0,
            control: (TRB_TYPE_LINK << 10) | (1 << 1) | 1,
        };
        unsafe {
            write_volatile(
                self.dma
                    .add(offset + (count - 1) * core::mem::size_of::<Trb>())
                    .cast::<Trb>(),
                link,
            )
        };
    }

    fn ring_doorbell(&self, slot: u8, target: u8) {
        compiler_fence(Ordering::Release);
        // DB[slot]: notify xHCI that the selected command/endpoint ring advanced.
        unsafe {
            write_volatile(
                self.doorbells.add(slot as usize * 4).cast::<u32>(),
                target as u32,
            )
        };
    }

    fn zero_input_context(&self) {
        unsafe {
            core::ptr::write_bytes(
                self.dma.add(self.device.base + INPUT_CONTEXT_OFF),
                0,
                self.context_size * 34,
            )
        };
    }

    fn input_write(&self, context: usize, dword: usize, value: u32) {
        let offset = self.device.base + INPUT_CONTEXT_OFF + context * self.context_size + dword * 4;
        unsafe { write_volatile(self.dma.add(offset).cast::<u32>(), value) };
    }

    fn data(&self) -> &[u8] {
        unsafe {
            core::slice::from_raw_parts(self.dma.add(self.device.base + DATA_OFF), DATA_CAPACITY)
        }
    }

    fn phys(&self, offset: usize) -> u64 {
        self.dma_phys + offset as u64
    }

    fn read_op32(&self, offset: usize) -> u32 {
        unsafe { read_volatile(self.operational.add(offset).cast::<u32>()) }
    }

    fn write_op32(&self, offset: usize, value: u32) {
        unsafe { write_volatile(self.operational.add(offset).cast::<u32>(), value) }
    }

    fn write_op64(&self, offset: usize, value: u64) {
        unsafe { write_volatile(self.operational.add(offset).cast::<u64>(), value) }
    }

    fn wait_op_bits(&self, offset: usize, mask: u32, set: bool) -> Result<(), Error> {
        self.wait_op_bits_bounded(offset, mask, set, SPIN_LIMIT)
    }

    fn wait_op_bits_bounded(&self, offset: usize, mask: u32, set: bool, mut spins: usize) -> Result<(), Error> {
        while spins != 0 {
            let value = self.read_op32(offset);
            if value == u32::MAX {
                break;
            }
            if (value & mask != 0) == set {
                return Ok(());
            }
            spins -= 1;
            syscall::yield_now();
        }
        Err(Error::ControllerTimeout)
    }
}

mod syscall {
    const SYS_PROCESS_YIELD: u64 = 21;
    const SYS_XHCI_INFO: u64 = 130;
    const SYS_MAP_MMIO: u64 = 131;
    const SYS_DMA_ALLOC: u64 = 132;

    pub fn yield_now() {
        unsafe {
            core::arch::asm!(
                "syscall",
                inlateout("rax") SYS_PROCESS_YIELD => _,
                lateout("rcx") _, lateout("r11") _,
                options(nostack)
            );
        }
    }

    pub fn xhci_info() -> Option<(u64, usize, bool)> {
        let address: u64;
        let size: u64;
        let direct: u64;
        unsafe {
            core::arch::asm!(
                "syscall",
                inlateout("rax") SYS_XHCI_INFO => address,
                lateout("rdx") size,
                lateout("r8") direct,
                lateout("rcx") _, lateout("r11") _,
                options(nostack)
            );
        }
        (address != 0 && address != u64::MAX).then_some((address, size as usize, direct == 1))
    }

    pub fn map_mmio(physical: u64, size: usize) -> Option<*mut u8> {
        let address: u64;
        unsafe {
            core::arch::asm!(
                "syscall",
                inlateout("rax") SYS_MAP_MMIO => address,
                in("rdi") physical,
                in("rsi") size as u64,
                lateout("rcx") _, lateout("r11") _,
                options(nostack)
            );
        }
        (address != 0 && address != u64::MAX).then_some(address as *mut u8)
    }

    pub fn dma_alloc(pages: usize) -> Option<(*mut u8, u64)> {
        let address: u64;
        let physical: u64;
        unsafe {
            core::arch::asm!(
                "syscall",
                inlateout("rax") SYS_DMA_ALLOC => address,
                in("rdi") pages as u64,
                lateout("rdx") physical,
                lateout("rcx") _, lateout("r11") _,
                options(nostack)
            );
        }
        (address != 0 && address != u64::MAX).then_some((address as *mut u8, physical))
    }
}
