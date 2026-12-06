//! sunlight-kbd — User-space PS/2 keyboard driver for SunlightOS.
//!
//! Receives raw scancodes from the kernel's IRQ1 router via syscall polling,
//! processes them into KeyEvents (tracking modifiers, translating to ASCII),
//! and forwards the formatted events to tty_server via IPC.

#![no_std]
#![no_main]

use sunlight_ipc::{
    debug_log, endpoint_create, getpid, ipc_call, ipc_call_timeout, ipc_recv, ipc_reply,
    nameserver_lookup_timeout, DevicedMsg, DriverCaps, DriverKind, DriverState, IpcMsg, KbdMsg,
    ProcessExit,
};

use sunlight_kbd::{
    sources::{modifier, Connection, Sources},
    Keyboard, Set1Decoder,
};

/// Syscall wrappers for keyboard-specific operations.
///
/// Pass the FULL endpoint capability token (u64), not a truncated u32: the
/// kernel resolves it to the real internal endpoint id so keyboard events are
/// queued on the same endpoint this driver receives on.
fn kbd_register(endpoint_token: u64) -> bool {
    let ret: u64;
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") 110u64 => ret,
            in("rdi") endpoint_token,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack)
        );
    }
    ret == 0
}

fn kbd_pop_scancode() -> Option<u8> {
    let ret: u64;
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") 112u64 => ret,
            lateout("rcx") _,
            lateout("r11") _,
            options(nostack)
        );
    }
    if ret == u64::MAX {
        None
    } else {
        Some(ret as u8)
    }
}

fn pack_short_name(name: &str) -> u64 {
    let bytes = name.as_bytes();
    let mut word = 0u64;
    let mut i = 0usize;
    while i < bytes.len().min(8) {
        word |= (bytes[i] as u64) << (i * 8);
        i += 1;
    }
    word
}

fn register_with_deviced(state: DriverState) {
    let Some(cap) = nameserver_lookup_timeout("deviced", 5) else {
        debug_log("[KBD] deviced unavailable; continuing without registration");
        return;
    };
    let meta = (DriverKind::Keyboard as u64) | ((state as u64) << 16);
    let caps = DriverCaps::INPUT | DriverCaps::KEYBOARD;
    let msg = IpcMsg::with_label(DevicedMsg::REGISTER_DRIVER)
        .word(0, pack_short_name("keyboard"))
        .word(1, getpid())
        .word(2, meta)
        .word(3, caps);
    match ipc_call_timeout(cap, msg, 20) {
        Ok(reply) if reply.label == DevicedMsg::REPLY => {
            debug_log("[KBD] registered with deviced");
        }
        _ => debug_log("[KBD] deviced registration failed; continuing"),
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    debug_log("[KBD] PANIC\n");
    loop {}
}

#[no_mangle]
pub extern "C" fn _start() -> ! {
    debug_log("[KBD] sunlight-kbd starting");

    let my_endpoint = endpoint_create();

    // Resolve tty BEFORE registering with the kernel IRQ1 router so that no
    // keyboard events (and their wake_pid) are delivered to this process while
    // it is still blocked resolving "tty" — keeping the lookup IPC clean.
    let tty_token = loop {
        if let Some(t) = nameserver_lookup_timeout("tty", 50) {
            break t;
        }
        sunlight_ipc::process_yield();
    };
    debug_log("[KBD] found tty, ready to process keys");

    if !kbd_register(my_endpoint.0) {
        register_with_deviced(DriverState::Failed);
        debug_log("[KBD] FATAL: kernel IRQ1 router registration failed\n");
        ProcessExit::exit(1);
    }
    debug_log("[KBD] registered with kernel IRQ1 router");
    register_with_deviced(DriverState::Ready);

    if !sunlight_ipc::nameserver_register(KbdMsg::DRIVER_ENDPOINT, my_endpoint) {
        debug_log("[KBD] USB input endpoint registration failed");
    } else {
        debug_log("[KBD] USB input endpoint ready");
    }

    let mut keyboard = Keyboard::default();
    let mut decoder = Set1Decoder::default();
    let mut sources = Sources::default();
    let mut usb_owner = 0;
    let mut connection = Connection::default();
    let mut repeat: Option<(u8, u64)> = None;
    let mut live_refresh: Option<u64> = None;
    loop {
        while let Some(scancode) = kbd_pop_scancode() {
            let Some((scancode, extended)) = decoder.push(scancode) else {
                continue;
            };
            let code = (scancode & 0x7f) | (u8::from(extended) << 7);
            let down = scancode & 0x80 == 0;
            if sources.ps2(code, down) {
                publish(&mut keyboard, tty_token, code, down);
            }
        }

        let message = if let Some((code, deadline)) = repeat {
            const REPEAT_INTERVAL_MS: u64 = 33;
            let now = sunlight_ipc::monotonic_millis();
            if !sources.usb_down(code) {
                repeat = None;
                continue;
            }
            // Give queued releases and detach snapshots priority over repeat,
            // even if presentation took longer than the repeat interval.
            if let Some(message) = sunlight_ipc::ipc_try_recv(my_endpoint) {
                message
            } else if now >= deadline {
                if live_refresh
                    .is_some_and(|time| now.saturating_sub(time) < KbdMsg::USB_REFRESH_MS)
                {
                    publish(&mut keyboard, tty_token, code, true);
                    repeat = Some((
                        code,
                        sunlight_ipc::monotonic_millis().saturating_add(REPEAT_INTERVAL_MS),
                    ));
                    continue;
                }
                // During delivery backpressure, a physical release may already
                // be in the USB queue. Only a refresh of the live state renews repeat.
                ipc_recv(my_endpoint)
            } else {
                let Some(message) = sunlight_ipc::ipc_recv_timeout(my_endpoint, deadline - now)
                else {
                    continue;
                };
                message
            }
        } else {
            ipc_recv(my_endpoint)
        };

        // IRQ1 only wakes this thread. Actual bytes come from the IRQ1 FIFO.
        if message.badge == 0 {
            continue;
        }
        if message.label != KbdMsg::USB_SNAPSHOT {
            ipc_reply(IpcMsg::with_label(0));
            continue;
        }
        if !sunlight_ipc::validate_session_caller(
            message.badge,
            sunlight_ipc::SESSION_CALLER_USB_MOUSE,
        ) {
            ipc_reply(IpcMsg::with_label(0));
            continue;
        }
        let mut previous_owner = false;
        if usb_owner != message.badge {
            usb_owner = message.badge;
            connection = Connection::default();
            previous_owner = true;
            debug_log("[KBD] USB HID source admitted");
        }
        let flags = message.words[3];
        let connected = flags & KbdMsg::USB_ATTACHED != 0;
        let mut edges = [(0, false); 28];
        let mut count = 0;
        let mut record = |key, down| {
            edges[count] = (key, down);
            count += 1;
        };
        if let Some(clear) = connection.accept(message.words[2], connected) {
            live_refresh = (connected && flags & KbdMsg::USB_LIVE_REFRESH != 0)
                .then(sunlight_ipc::monotonic_millis);
            if previous_owner || clear {
                sources.usb([0; 14], &mut record);
                repeat = None;
            }
            if connected {
                let mut keys = [0; 14];
                keys[..8].copy_from_slice(&message.words[0].to_le_bytes());
                keys[8..].copy_from_slice(&message.words[1].to_le_bytes()[..6]);
                sources.usb(keys, &mut record);
            }
        }
        // Acknowledge the snapshot before synchronous presentation in TTY.
        // Lock changes made by these events are returned on the next sync.
        ipc_reply(IpcMsg::with_label(KbdMsg::USB_SNAPSHOT_ACK).word(0, u64::from(keyboard.leds())));
        for &(key, down) in &edges[..count] {
            publish(&mut keyboard, tty_token, key, down);
            if down && repeatable(key) {
                repeat = Some((key, sunlight_ipc::monotonic_millis().saturating_add(500)));
            }
        }
    }
}

fn repeatable(code: u8) -> bool {
    !modifier(code) && !matches!(code, 0x3a..=0x46 | 0x57 | 0x58 | 0xb7)
}

fn publish(keyboard: &mut Keyboard, tty: sunlight_ipc::CapabilityToken, code: u8, down: bool) {
    let (raw, commit) = keyboard.process(
        (code & 0x7f) | if down { 0 } else { 0x80 },
        code & 0x80 != 0,
    );
    let _ = ipc_call(tty, IpcMsg::with_label(KbdMsg::KEY_EVENT).word(0, raw));
    if let Some(commit) = commit {
        let _ = ipc_call(tty, IpcMsg::with_label(KbdMsg::KEY_EVENT).word(0, commit));
    }
}
