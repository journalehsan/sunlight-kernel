//! Ring-3 USB HID boot-mouse service.

#![no_std]
#![no_main]

mod storage_ipc;
mod usb_mouse;

use sunlight_ipc::{
    getpid, ipc_call_timeout, nameserver_lookup, process_yield, DevicedMsg, DriverCaps, DriverKind,
    DriverState, IpcMsg, KbdMsg, MouseMsg, PointerReport, ProcessExit,
};

use sunlight_usb_mouse::keyboard::{Snapshot, Snapshots};

const FORWARD_TIMEOUT_MS: u64 = 50;

fn debug_log(message: &str) {
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") 99u64 => _,
            in("rdi") message.as_ptr() as u64,
            in("rsi") message.len() as u64,
            lateout("rcx") _, lateout("r11") _,
            options(nostack)
        );
    }
}

fn pack_short_name(name: &str) -> u64 {
    let mut word = 0;
    let bytes = name.as_bytes();
    let mut index = 0;
    while index < bytes.len().min(8) {
        word |= (bytes[index] as u64) << (index * 8);
        index += 1;
    }
    word
}

fn register_with_deviced(state: DriverState) {
    let Some(deviced) = sunlight_ipc::nameserver_lookup_timeout("deviced", 5) else {
        return;
    };
    let metadata = (DriverKind::Mouse as u64) | ((state as u64) << 16);
    let message = IpcMsg::with_label(DevicedMsg::REGISTER_DRIVER)
        .word(0, pack_short_name("usbmouse"))
        .word(1, getpid())
        .word(2, metadata)
        .word(
            3,
            DriverCaps::INPUT | DriverCaps::POINTER | DriverCaps::RELATIVE_MOTION,
        );
    let _ = ipc_call_timeout(deviced, message, 20);
}

fn diagnose_error(error: usb_mouse::Error, port: u8) {
    #[cfg(feature = "usb_mouse_debug")]
    {
        use core::fmt::Write;
        let mut line = DiagnosticLine::new();
        let _ = write!(
            line,
            "[USB-MOUSE] time={} port={} error={:?}",
            sunlight_ipc::monotonic_millis(),
            port,
            error
        );
        // Keep runtime error logging bounded even with a failing endpoint.
        static REMAINING: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(32);
        if REMAINING
            .fetch_update(
                core::sync::atomic::Ordering::Relaxed,
                core::sync::atomic::Ordering::Relaxed,
                |n| n.checked_sub(1),
            )
            .is_ok()
        {
            sunlight_ipc::input_diag::emit(sunlight_ipc::input_diag::Source::Usb, line.as_str());
        }
    }
    #[cfg(not(feature = "usb_mouse_debug"))]
    let _ = (error, port);
}

#[cfg(feature = "usb_mouse_debug")]
type DiagnosticLine = sunlight_ipc::input_diag::Line;

fn dispatch(
    event: usb_mouse::MouseEvent,
    tty: sunlight_ipc::CapabilityToken,
    previous: &mut u8,
    _generation: u64,
) -> bool {
    let report = PointerReport::new(event.dx, event.dy, event.buttons);
    let edge = *previous != event.buttons;
    let message = IpcMsg::with_label(MouseMsg::RAW_MOTION)
        .word(0, report.pack())
        .word(1, 1)
        .word(2, if edge { MouseMsg::BUTTON_EDGE } else { 0 })
        .word(3, MouseMsg::USB_SOURCE);
    let timeout = if edge {
        MouseMsg::BUTTON_ROUTE_TIMEOUT_MS + 2 * FORWARD_TIMEOUT_MS
    } else {
        FORWARD_TIMEOUT_MS
    };
    let delivered = ipc_call_timeout(tty, message, timeout).is_ok();
    #[cfg(feature = "usb_mouse_debug")]
    usb_mouse::storage_evidence(format_args!(
        "[USB-HID-PUB] time={} mouse={} buttons={} dx={} dy={} ack={}",
        sunlight_ipc::monotonic_millis(),
        _generation,
        event.buttons,
        event.dx,
        event.dy,
        delivered
    ));
    #[cfg(feature = "usb_mouse_debug")]
    if edge {
        usb_mouse::trace_route(*previous, event.buttons, delivered, _generation);
    }
    if delivered {
        *previous = event.buttons;
    }
    if event.wheel != 0 {
        // USB HID positive wheel values mean scrolling up; the UI event ABI
        // uses positive values for scrolling down.
        let delta = event.wheel.saturating_neg();
        let message = IpcMsg::with_label(MouseMsg::RAW_WHEEL).word(0, delta as u16 as u64);
        let _ = ipc_call_timeout(tty, message, FORWARD_TIMEOUT_MS);
    }
    delivered
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    debug_log("[USB-MOUSE] PANIC\n");
    ProcessExit::exit(101);
}

#[no_mangle]
pub extern "C" fn _start() -> ! {
    debug_log("[USB-MOUSE] ring-3 xHCI HID driver starting\n");
    if let Err(error) = usb_mouse::init() {
        diagnose_error(error, 0);
        debug_log("[USB-MOUSE] no usable xHCI boot mouse\n");
        register_with_deviced(DriverState::Failed);
        ProcessExit::exit(1);
    }
    register_with_deviced(DriverState::Starting);

    let tty = loop {
        if let Some(cap) = nameserver_lookup("tty") {
            break cap;
        }
        process_yield();
    };
    debug_log("[USB-MOUSE] tty input router ready\n");

    // The xHCI driver currently exposes polling, not an IRQ wait endpoint.
    // Use the existing receive deadline to park between empty polls (100 Hz),
    // matching the HID cadence without burning a core on immediate yields.
    let mut storage = storage_ipc::Server::register();
    let poll_wait = sunlight_ipc::endpoint_create();
    let mut router = HidRouter {
        tty,
        previous: 0,
        pending_buttons: None,
        keyboard: Snapshots::new(),
        endpoint: None,
        next_sync: 0,
        confirmed: 0,
        leds: None,
    };
    loop {
        router.publish();
        if let Some((generation, leds)) = router.leds.take() {
            usb_mouse::keyboard_leds(generation, leds);
        }
        if let Some(server) = &mut storage {
            server.receive(0);
            server.run_next(&mut router);
        }
        let event = usb_mouse::poll(router.pending_buttons.is_none(), router.keyboard.has_room());
        if matches!(event, usb_mouse::Poll::Idle) {
            if let Some(server) = &mut storage {
                server.idle_wait();
            } else {
                let _ = sunlight_ipc::ipc_recv_timeout(poll_wait, 10);
            }
        } else {
            router.accept(event);
        }
    }
}

struct HidRouter {
    tty: sunlight_ipc::CapabilityToken,
    previous: u8,
    pending_buttons: Option<(u8, u64)>,
    keyboard: Snapshots,
    endpoint: Option<sunlight_ipc::CapabilityToken>,
    next_sync: u64,
    confirmed: u64,
    leds: Option<(u64, u8)>,
}

impl HidRouter {
    fn publish(&mut self) {
        if let Some((buttons, generation)) = self.pending_buttons {
            let snapshot = usb_mouse::MouseEvent {
                buttons,
                ..usb_mouse::MouseEvent::released()
            };
            if dispatch(snapshot, self.tty, &mut self.previous, generation) {
                self.pending_buttons = None;
            }
        }
        let now = sunlight_ipc::monotonic_millis();
        if let Some(snapshot) = self.keyboard.next(now >= self.next_sync) {
            if self.endpoint.is_none() {
                self.endpoint = sunlight_ipc::nameserver_lookup_timeout(
                    KbdMsg::DRIVER_ENDPOINT,
                    FORWARD_TIMEOUT_MS,
                );
            }
            if let Some(endpoint) = self.endpoint {
                let mut packed = [0; 16];
                packed[..14].copy_from_slice(&snapshot.keys);
                let flags = if snapshot.attached {
                    KbdMsg::USB_ATTACHED
                        | if self.keyboard.is_drained() {
                            KbdMsg::USB_LIVE_REFRESH
                        } else {
                            0
                        }
                } else {
                    0
                };
                let message = IpcMsg::with_label(KbdMsg::USB_SNAPSHOT)
                    .word(0, u64::from_le_bytes(packed[..8].try_into().unwrap()))
                    .word(1, u64::from_le_bytes(packed[8..].try_into().unwrap()))
                    .word(2, snapshot.generation)
                    .word(3, flags);
                match ipc_call_timeout(endpoint, message, FORWARD_TIMEOUT_MS) {
                    Ok(reply) if reply.label == KbdMsg::USB_SNAPSHOT_ACK => {
                        #[cfg(feature = "usb_mouse_debug")]
                        if !self.keyboard.is_drained() {
                            if option_env!("SUNLIGHT_USB_ACTIVE_TEST") == Some("1") {
                                usb_mouse::storage_evidence(format_args!(
                                    "[USB-TEST] shift-ack={}", snapshot.keys[1] == 0x2a
                                ));
                            }
                            usb_mouse::storage_evidence(format_args!(
                                "[USB-HID-PUB] time={} keyboard={} attached={}",
                                sunlight_ipc::monotonic_millis(),
                                snapshot.generation,
                                snapshot.attached
                            ));
                        }
                        if snapshot.attached {
                            if self.confirmed != snapshot.generation {
                                self.confirmed = snapshot.generation;
                                debug_log("[USB-HID] keyboard input route ready\n");
                            }
                            self.leds = Some((snapshot.generation, (reply.words[0] & 7) as u8));
                        }
                        self.keyboard.acknowledge(snapshot);
                        self.next_sync = now.saturating_add(KbdMsg::USB_REFRESH_MS);
                    }
                    Err(
                        sunlight_ipc::IpcCallError::Timeout | sunlight_ipc::IpcCallError::QueueFull,
                    ) => {}
                    _ => self.endpoint = None,
                }
            }
        }
    }

    fn accept(&mut self, event: usb_mouse::Poll) {
        match event {
            usb_mouse::Poll::Attached => {
                register_with_deviced(DriverState::Ready);
                debug_log("[USB-MOUSE] boot mouse ready\n");
            }
            usb_mouse::Poll::Detached(generation) => {
                if !dispatch(
                    usb_mouse::MouseEvent::released(),
                    self.tty,
                    &mut self.previous,
                    generation,
                ) {
                    self.pending_buttons = Some((0, generation));
                } else {
                    self.pending_buttons = None;
                }
                register_with_deviced(DriverState::Starting);
                debug_log("[USB-MOUSE] boot mouse detached\n");
            }
            usb_mouse::Poll::Report(event, generation) => {
                let buttons = event.buttons;
                self.pending_buttons = (!dispatch(event, self.tty, &mut self.previous, generation))
                    .then_some((buttons, generation));
            }
            usb_mouse::Poll::KeyboardAttached(generation) => {
                self.keyboard.push(Snapshot::new(generation, true, [0; 14]));
                debug_log("[USB-HID] boot keyboard ready\n");
            }
            usb_mouse::Poll::KeyboardDetached(generation) => {
                self.keyboard
                    .push(Snapshot::new(generation, false, [0; 14]));
                debug_log("[USB-HID] boot keyboard detached\n");
            }
            usb_mouse::Poll::KeyboardReport(generation, keys) => {
                self.keyboard.push(Snapshot::new(generation, true, keys));
            }
            usb_mouse::Poll::Idle => {}
        }
    }
}
