use super::*;
use usb_msc::{Error as MscError, Interface, ReadOnlyDisk};

pub(crate) fn storage_log(args: core::fmt::Arguments<'_>) {
    use core::fmt::Write;
    let mut line = sunlight_ipc::input_diag::Line::new();
    let _ = writeln!(line, "{}", args);
    crate::debug_log(line.as_str());
}

pub(super) fn has_interface(mut descriptors: &[u8]) -> bool {
    while let Some(&size) = descriptors.first() {
        let size = usize::from(size);
        if size < 2 || size > descriptors.len() {
            return false;
        }
        let (descriptor, rest) = descriptors.split_at(size);
        if size >= 9 && descriptor[1] == 4 && descriptor[5] == 8 {
            return true;
        }
        descriptors = rest;
    }
    false
}

fn endpoint_id(address: u8) -> u8 {
    (address & 15) * 2 + u8::from(address & 0x80 != 0)
}

impl XhciMouse {
    pub(super) fn enumerate_storage(&mut self, interface: Interface) -> Result<(), Error> {
        if self.device.port_speed != 3 {
            return Err(Error::Storage(MscError::Unsupported));
        }
        self.control_no_data(
            0,
            REQUEST_SET_CONFIGURATION,
            u16::from(interface.configuration),
            0,
        )?;
        self.zero_input_context();
        let endpoints = [
            (interface.input, self.device.bulk_in.offset, 6),
            (interface.output, self.device.bulk_out.offset, 2),
        ];
        let input = endpoint_id(interface.input.address);
        let output = endpoint_id(interface.output.address);
        self.input_write(0, 1, 1 | (1 << input) | (1 << output));
        for word in 0..4 {
            let context = unsafe {
                self.dma
                    .add(self.device.base + DEVICE_CONTEXT_OFF)
                    .cast::<u32>()
            };
            self.input_write(1, word, unsafe { read_volatile(context.add(word)) });
        }
        self.input_write(
            1,
            0,
            (u32::from(self.device.port_speed) << 20) | (u32::from(input.max(output)) << 27),
        );
        for (endpoint, offset, kind) in endpoints {
            let context = 1 + usize::from(endpoint_id(endpoint.address));
            let ring = self.phys(offset);
            self.input_write(
                context,
                1,
                (3 << 1) | (kind << 3) | (u32::from(endpoint.max_packet) << 16),
            );
            self.input_write(context, 2, ring as u32 | 1);
            self.input_write(context, 3, (ring >> 32) as u32);
            self.input_write(context, 4, u32::from(endpoint.max_packet));
        }
        self.command(Trb {
            parameter: self.phys(self.device.base + INPUT_CONTEXT_OFF),
            status: 0,
            control: (TRB_TYPE_CONFIGURE_ENDPOINT << 10) | (u32::from(self.device.slot_id) << 24),
        })?;
        let max_lun = match self.control_in(0xa1, 0xfe, 0, u16::from(interface.number), 1) {
            Ok(1) if self.data()[0] <= 15 => self.data()[0],
            Ok(_) => return Err(Error::Storage(MscError::Status)),
            Err(Error::TransferStall) => {
                let dequeue = self.next_dequeue(&self.device.ep0_ring);
                self.restore_endpoint(1, dequeue)?;
                0
            }
            Err(error) => return Err(error),
        };
        self.device.storage = Some(interface);
        storage_log(format_args!(
            "[USB-MSC-R3] bind port={} slot={} generation={} if={} lun=0 max_lun={} in={:#x}/{} out={:#x}/{}",
            self.device.port, self.device.slot_id, self.device.generation,
            interface.number, max_lun, interface.input.address, input, interface.output.address, output,
        ));
        if RUNTIME {
            let actual = self.control_in(
                0x80,
                REQUEST_GET_DESCRIPTOR,
                u16::from(DESCRIPTOR_DEVICE) << 8,
                0,
                18,
            )?;
            if actual != 18 || self.data()[1] != DESCRIPTOR_DEVICE {
                return Err(Error::BadDescriptor);
            }
            self.device.usb_id = u32::from_le_bytes(self.data()[8..12].try_into().unwrap());
            if option_env!("SUNLIGHT_USB_PROVISION") == Some("1") {
                let index = self.data()[16];
                self.device.serial_number = if index != 0 &&
                    self.control_in(0x80, REQUEST_GET_DESCRIPTOR, 0x300 | u16::from(index), 0x409, 34) == Ok(34) &&
                    self.data()[..2] == [34,3] {
                    let mut digits = [0;16];
                    let valid = self.data()[2..34].chunks_exact(2).zip(&mut digits).all(|(pair,digit)| {
                        *digit = pair[0]; pair[1] == 0 && digit.is_ascii_hexdigit()
                    });
                    core::str::from_utf8(&digits).ok().filter(|_| valid)
                        .and_then(|text| u64::from_str_radix(text,16).ok())
                } else { None };
            }
        }
        self.prepare_storage().map_err(Error::Storage)?;
        self.device.class = Some(Class::Storage);
        Ok(())
    }

    fn next_dequeue(&self, ring: &ProducerRing) -> u64 {
        self.phys(ring.offset + ring.enqueue * core::mem::size_of::<Trb>()) | u64::from(ring.cycle)
    }

    fn restore_endpoint(&mut self, endpoint: u8, dequeue: u64) -> Result<(), Error> {
        let context =
            self.device.base + DEVICE_CONTEXT_OFF + usize::from(endpoint) * self.context_size;
        let state = unsafe { read_volatile(self.dma.add(context).cast::<u32>()) } & 7;
        let route = (u32::from(endpoint) << 16) | (u32::from(self.device.slot_id) << 24);
        let operation = match state {
            1 => Some(TRB_TYPE_STOP_ENDPOINT),
            2 => Some(TRB_TYPE_RESET_ENDPOINT),
            3 => None,
            _ => return Err(Error::TransferFailed),
        };
        if let Some(operation) = operation {
            self.command(Trb {
                parameter: 0,
                status: 0,
                control: (operation << 10) | route,
            })?;
        }
        self.command(Trb {
            parameter: dequeue,
            status: 0,
            control: (TRB_TYPE_SET_DEQUEUE << 10) | route,
        })?;
        Ok(())
    }

    fn prepare_storage(&mut self) -> Result<(), MscError> {
        let generation = self.device.generation;
        let mut disk = ReadOnlyDisk::initialize(StorageTransport {
            controller: self,
            generation,
            wait: None,
            router: None,
        })?;
        let (blocks, size) = disk.geometry();
        storage_log(format_args!(
            "[USB-MSC-R3] capacity generation={generation} blocks={blocks} block_size={size}"
        ));
        if RUNTIME {
            let wp = if option_env!("SUNLIGHT_USB_PROVISION") == Some("1") {
                disk.write_protected().ok()
            } else { None };
            self.device.storage_state = Some(disk.into_state());
            self.device.write_protected = wp;
            if option_env!("SUNLIGHT_USB_PROVISION") == Some("1") {
                storage_log(format_args!("[USB-MEDIUM] connection={generation} usb={:#x} wp={wp:?}", self.device.usb_id));
            }
            return Ok(());
        }
        let mut bytes = [0; PAGE_SIZE];
        let size = size as usize;
        let lba = option_env!("SUNLIGHT_USB_DIAG_LBA")
            .unwrap_or("0")
            .parse::<u64>()
            .map_err(|_| MscError::Unsupported)?;
        let count = option_env!("SUNLIGHT_USB_DIAG_BLOCKS")
            .unwrap_or("2")
            .parse::<usize>()
            .map_err(|_| MscError::Unsupported)?;
        let length = count.checked_mul(size).ok_or(MscError::Unsupported)?;
        if count == 0 || length > bytes.len() {
            return Err(MscError::Unsupported);
        }
        disk.read(lba, &mut bytes[..size])?;
        report_read(generation, lba, 1, &bytes[..size]);
        if count > 1 {
            disk.read(lba, &mut bytes[..length])?;
            report_read(generation, lba, count, &bytes[..length]);
        }
        Ok(())
    }
}

fn report_read(generation: u64, lba: u64, blocks: usize, bytes: &[u8]) {
    let checksum = bytes.iter().fold(0xcbf29ce484222325u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
    });
    let fixture = lba == 0
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| *byte == ((index * 29 + index / 512 * 17) & 255) as u8);
    storage_log(format_args!(
        "[USB-MSC-R3] read generation={generation} lba={lba} blocks={blocks} bytes={} fnv1a64={checksum:016x} fixture={fixture}",
        bytes.len()
    ));
}

struct StorageTransport<'a> {
    controller: &'a mut XhciMouse,
    generation: u64,
    wait: Option<&'a mut dyn FnMut()>,
    router: Option<&'a mut crate::HidRouter>,
}

impl StorageTransport<'_> {
    fn present(&self) -> Result<Interface, MscError> {
        let controller = &self.controller;
        let device = &controller.device;
        if controller.faulted
            || device.generation != self.generation
            || controller.read_op32(XhciMouse::port_offset(device.port))
                & (PORT_CCS | PORT_PED | PORT_CSC)
                != PORT_CCS | PORT_PED
        {
            return Err(MscError::Offline);
        }
        device.storage.ok_or(MscError::Offline)
    }
}

fn transport_error(error: Error) -> MscError {
    match error {
        Error::TransferStall => MscError::Stall,
        Error::ControllerTimeout => MscError::Timeout,
        _ => MscError::Transport,
    }
}

impl usb_msc::Transport for StorageTransport<'_> {
    fn bulk(&mut self, input: bool, bytes: &mut [u8]) -> Result<usize, MscError> {
        let interface = self.present()?;
        if bytes.is_empty() || bytes.len() > PAGE_SIZE {
            return Err(MscError::Unsupported);
        }
        let controller = &mut self.controller;
        let tag = controller.next_tag().map_err(transport_error)?;
        let (address, ring) = if input {
            (interface.input.address, &mut controller.device.bulk_in)
        } else {
            (interface.output.address, &mut controller.device.bulk_out)
        };
        let offset = controller.device.base + BULK_DATA_OFF;
        let buffer = unsafe { controller.dma.add(offset) };
        if !input {
            unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len()) };
        }
        let Some(pointer) = XhciMouse::push_trbs(
            controller.dma,
            controller.dma_phys,
            ring,
            &[
                Trb {
                    parameter: controller.dma_phys + offset as u64,
                    status: bytes.len() as u32,
                    control: (TRB_TYPE_NORMAL << 10) | (1 << 4),
                },
                XhciMouse::event_data(tag),
            ],
        ) else {
            controller.faulted = true;
            return Err(MscError::Transport);
        };
        let reused = ring.reused;
        let endpoint = endpoint_id(address);
        controller.ring_doorbell(controller.device.slot_id, endpoint);
        if input && bytes.len() >= 512 {
            trace!(
                controller,
                "bulk-submit",
                "endpoint={} trb={:#x} tag={:#x} bytes={}",
                endpoint,
                pointer,
                tag,
                bytes.len()
            );
        }
        let deadline = sunlight_ipc::monotonic_millis().saturating_add(1000);
        let event = loop {
            if let Err(error) = self.present() {
                #[cfg(feature = "usb_retirement_test")]
                if input && bytes.len() == 1024 {
                    self.controller.retired_sample = Some((
                        Trb {
                            control: (32 << 10) | (1 << 2) | (u32::from(endpoint) << 16)
                                | (u32::from(self.controller.device.slot_id) << 24),
                            parameter: tag,
                            status: 1 << 24,
                        },
                        self.generation,
                        pointer,
                    ));
                }
                storage_log(format_args!(
                    "[USB-MSC-R3] cancelled generation={} endpoint={endpoint} trb={pointer:#x}",
                    self.generation
                ));
                return Err(error);
            }
            let controller = &mut self.controller;
            #[cfg(feature = "usb_retirement_test")]
            let injected = if input && bytes.len() == 1024 && controller.retired_sample
                .is_some_and(|(_, old, _)| old != self.generation) {
                controller.retired_sample.take().map(|(old, generation, old_td)| {
                    let accepted = tagged_transfer_matches(
                        old.control,
                        old.parameter,
                        controller.device.slot_id,
                        endpoint,
                        tag,
                    );
                    storage_log(format_args!("[USB-09E] decoder old_gen={generation} new_gen={} old_tag={:#x} new_tag={tag:#x} old_trb={old_td:#x} new_trb={pointer:#x} slot={} ep={endpoint} dma={:#x} accepted={accepted}",
                        self.generation, old.parameter, controller.device.slot_id, controller.phys(offset)));
                    old
                })
            } else { None };
            #[cfg(not(feature = "usb_retirement_test"))]
            let injected: Option<Trb> = None;
            let event = injected.or_else(|| controller.pop_event());
            if let Some(event) = event {
                if tagged_transfer_matches(
                    event.control,
                    event.parameter,
                    controller.device.slot_id,
                    endpoint,
                    tag,
                ) {
                    break match event.completion_code() {
                        COMPLETION_SUCCESS | COMPLETION_SHORT_PACKET => event,
                        COMPLETION_STALL => return Err(MscError::Stall),
                        _ => return Err(MscError::Transport),
                    };
                }
                if is_stopped_completion(event.control, event.status) {
                    continue;
                }
                if pointer_transfer_matches(
                    event.control,
                    event.parameter,
                    controller.device.slot_id,
                    endpoint,
                    &[pointer],
                ) && is_error_completion(event.status)
                {
                    if reused {
                        storage_log(format_args!(
                            "[USB-R3] ambiguous bulk completion after ring reuse; controller fenced"
                        ));
                        controller.faulted = true;
                        return Err(MscError::Transport);
                    }
                    return match event.completion_code() {
                        COMPLETION_STALL => Err(MscError::Stall),
                        _ => Err(MscError::Transport),
                    };
                }
                if [&controller.other, &controller.third].iter().any(|device| {
                    device.completion.is_some_and(|completion| {
                        completion.parameter == event.parameter
                            && completion.control == event.control
                    })
                }) {
                    trace!(
                        controller,
                        "hid-completion-during-bulk",
                        "hid_slot={} bulk_endpoint={}",
                        event.control >> 24,
                        endpoint
                    );
                }
            }
            if sunlight_ipc::monotonic_millis() >= deadline {
                // A timed-out TD can still access the shared bounce buffer.
                controller.faulted = true;
                return Err(MscError::Timeout);
            }
            if let Some(router) = self.router.as_deref_mut() {
                for index in 0..2 {
                    let device = if index == 0 {
                        &controller.other
                    } else {
                        &controller.third
                    };
                    if !device.completion.is_some_and(|trb| {
                        matches!(
                            trb.completion_code(),
                            COMPLETION_SUCCESS | COMPLETION_SHORT_PACKET
                        )
                    }) || controller.read_op32(XhciMouse::port_offset(device.port))
                        & (PORT_CCS | PORT_PED | PORT_CSC)
                        != PORT_CCS | PORT_PED
                        || !match device.class {
                            Some(Class::Mouse) => router.pending_buttons.is_none(),
                            Some(Class::Keyboard) => router.keyboard.has_room(),
                            _ => false,
                        }
                    {
                        continue;
                    }
                    let other = if index == 0 {
                        &mut controller.other
                    } else {
                        &mut controller.third
                    };
                    core::mem::swap(&mut controller.device, other);
                    let report = controller.poll_once();
                    if option_env!("SUNLIGHT_USB_ACTIVE_TEST") == Some("1")
                        && matches!(&report, Poll::Report(event, _) if event.dx == 37)
                    {
                        crate::storage_ipc::ACTION_EDGE.store(true, core::sync::atomic::Ordering::Relaxed);
                    }
                    let other = if index == 0 {
                        &mut controller.other
                    } else {
                        &mut controller.third
                    };
                    core::mem::swap(&mut controller.device, other);
                    router.accept(report);
                    router.publish();
                }
            }
            if event.is_none() {
                if let Some(wait) = self.wait.as_mut() {
                    wait();
                } else {
                    syscall::yield_now();
                }
            }
        };
        let actual = if event.control & sunlight_usb_mouse::xhci_event::EVENT_DATA_FLAG != 0 {
            event_data_length(event.status)
        } else {
            transfer_length(bytes.len(), event.status).ok_or(MscError::Transport)?
        };
        if actual > bytes.len() {
            return Err(MscError::Transport);
        }
        if input && bytes.len() >= 512 {
            trace!(
                self.controller,
                "bulk-complete",
                "endpoint={} trb={:#x} actual={}",
                endpoint,
                pointer,
                actual
            );
        }
        self.present()?;
        if input {
            unsafe { core::ptr::copy_nonoverlapping(buffer, bytes.as_mut_ptr(), actual) };
        }
        Ok(actual)
    }

    fn clear_halt(&mut self, input: bool) -> Result<(), MscError> {
        let interface = self.present()?;
        let controller = &mut self.controller;
        let (address, ring) = if input {
            (interface.input.address, &controller.device.bulk_in)
        } else {
            (interface.output.address, &controller.device.bulk_out)
        };
        let dequeue = controller.next_dequeue(ring);
        controller
            .control_no_data(2, 1, 0, u16::from(address))
            .map_err(transport_error)?;
        controller
            .restore_endpoint(endpoint_id(address), dequeue)
            .map_err(transport_error)
    }

    fn reset(&mut self) -> Result<(), MscError> {
        let interface = self.present()?;
        self.controller
            .control_no_data(0x21, 0xff, 0, u16::from(interface.number))
            .map_err(transport_error)?;
        self.clear_halt(true)?;
        self.clear_halt(false)
    }
}

const RUNTIME: bool = matches!(option_env!("SUNLIGHT_USB_RUNTIME"), Some(value) if value.as_bytes().len() == 1 && value.as_bytes()[0] == b'1');

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct StorageDevice {
    pub write_protected: Option<bool>,
    pub serial_number: Option<u64>,
    pub controller_generation: u64,
    pub generation: u64,
    pub port: u8,
    pub usb_id: u32,
    pub blocks: u64,
    pub block_size: u32,
}

pub(crate) fn runtime_supported() -> bool {
    RUNTIME && unsafe { DRIVER_READY && (*addr_of!(DRIVER).cast::<XhciMouse>()).direct }
}

fn describe(controller: &XhciMouse, device: &Device) -> Option<StorageDevice> {
    if controller.faulted
        || device.class != Some(Class::Storage)
        || controller.read_op32(XhciMouse::port_offset(device.port))
            & (PORT_CCS | PORT_PED | PORT_CSC)
            != PORT_CCS | PORT_PED
    {
        return None;
    }
    let (blocks, block_size) = device.storage_state.as_ref()?.geometry();
    Some(StorageDevice {
        write_protected: device.write_protected,
        serial_number: device.serial_number,
        // The direct admission record allows only generation 1 for this boot.
        controller_generation: 1,
        generation: device.generation,
        port: device.port,
        usb_id: device.usb_id,
        blocks,
        block_size,
    })
}

pub(crate) fn storage_device(index: usize) -> Option<StorageDevice> {
    if !runtime_supported() {
        return None;
    }
    let controller = unsafe { &*addr_of!(DRIVER).cast::<XhciMouse>() };
    [&controller.device, &controller.other, &controller.third]
        .iter()
        .find(|dev| usize::from(dev.port) == index && dev.class == Some(Class::Storage))
        .and_then(|dev| describe(controller, dev))
}

pub(crate) fn storage_read(
    device: StorageDevice,
    lba: u64,
    bytes: &mut [u8],
    router: &mut crate::HidRouter,
    wait: &mut dyn FnMut(),
) -> Result<(), MscError> {
    if storage_device(usize::from(device.port)) != Some(device) {
        return Err(MscError::Offline);
    }
    // The single service thread owns the controller. The wait callback only
    // services IPC bookkeeping and cannot access the controller.
    let controller = unsafe { &mut *addr_of_mut!(DRIVER).cast::<XhciMouse>() };
    for _ in 0..3 {
        if controller.device.generation != device.generation {
            controller.rotate_devices();
            continue;
        }
        let state = controller
            .device
            .storage_state
            .take()
            .ok_or(MscError::Offline)?;
        let mut disk = state.attach(StorageTransport {
            controller,
            generation: device.generation,
            wait: Some(wait),
            router: Some(router),
        });
        let result = disk.read(lba, bytes);
        let state = disk.into_state();
        controller.device.storage_state = Some(state);
        return result;
    }
    Err(MscError::Offline)
}
