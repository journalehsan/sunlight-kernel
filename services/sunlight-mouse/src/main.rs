//! sunlight-mouse — User-space PS/2 mouse driver for SunlightOS.
//!
//! Initializes the 8042 controller's auxiliary port, receives raw IRQ12 bytes
//! from the kernel via IPC, parses PS/2 pointing-device packets, and forwards raw relative
//! motion (dx/dy/buttons) to tty_server, which owns active-session routing for
//! both the graphical desktop and terminal UIs.

#![no_std]
#![no_main]

use sunlight_ipc::{
    endpoint_create, getpid, ipc_call_timeout, nameserver_lookup, nameserver_lookup_timeout,
    nameserver_register, process_yield, query_display_metrics, DevicedMsg, DisplayMetrics,
    DriverCaps, DriverKind, DriverState, IpcMsg, MouseMsg, PointerReport, ProcessExit,
};
use sunlight_mouse::ps2::decode_relative_axes;
use sunlight_mouse::synaptics::{Clickpad, Report};

mod profile;
use profile::{select_profile, FP_SHIFT};

/// Set to true to print raw packet bytes and decoded dx/dy on every complete packet.
const MOUSE_DEBUG: bool = false;
const DIAG_LOG_INTERVAL: u64 = 64;
const TIMEOUT_LOG_INTERVAL: u64 = 64;
const NICED_SET_NICE: u64 = 0x9010;
const NICED_REPLY: u64 = 0x90FF;
const MOUSE_INPUT_NICE: i8 = -10;
const INPUT_FORWARD_TIMEOUT_MS: u64 = 50;

#[derive(Clone, Copy)]
struct MouseDiagnostics {
    /// Total PS/2 packets parsed (including button-only events).
    ps2_packet_count: u64,
    /// Number of coalesced motion batches forwarded upstream.
    coalesced_batch_count: u64,
    /// Number of PS/2 packets absorbed into coalesced batches.
    coalesced_packet_total: u64,
    raw_dx_min: i16,
    raw_dx_max: i16,
    raw_dy_min: i16,
    raw_dy_max: i16,
    /// Times cursor position was clamped to screen edges.
    clamped_motion_count: u64,
    /// Overflow / mis-framed packets discarded by the packet parser.
    dropped_packet_count: u64,
    /// Drops reported by the kernel IRQ12 ring buffer.
    kernel_raw_drop_count: u64,
    /// Times the fast-acceleration zone (magnitude > normal_max_magnitude) was applied.
    accel_fast_count: u64,
    /// Normalized report batches accepted by the TTY input router.
    forwarded_reports: u64,
    /// Times motion was suppressed by a future jitter/click-stabilize filter (unused — future).
    #[allow(dead_code)]
    filtered_packets: u64,
    /// Times post-click motion was suppressed by click_stabilize (unused — future).
    #[allow(dead_code)]
    click_stabilized_count: u64,
}

impl MouseDiagnostics {
    const fn new() -> Self {
        Self {
            ps2_packet_count: 0,
            coalesced_batch_count: 0,
            coalesced_packet_total: 0,
            raw_dx_min: i16::MAX,
            raw_dx_max: i16::MIN,
            raw_dy_min: i16::MAX,
            raw_dy_max: i16::MIN,
            clamped_motion_count: 0,
            dropped_packet_count: 0,
            kernel_raw_drop_count: 0,
            accel_fast_count: 0,
            forwarded_reports: 0,
            filtered_packets: 0,
            click_stabilized_count: 0,
        }
    }

    fn record_motion(&mut self, raw_dx: i16, raw_dy: i16, clamped: bool, accel_fast: bool) {
        self.ps2_packet_count += 1;
        self.raw_dx_min = self.raw_dx_min.min(raw_dx);
        self.raw_dx_max = self.raw_dx_max.max(raw_dx);
        self.raw_dy_min = self.raw_dy_min.min(raw_dy);
        self.raw_dy_max = self.raw_dy_max.max(raw_dy);
        if clamped {
            self.clamped_motion_count += 1;
        }
        if accel_fast {
            self.accel_fast_count += 1;
        }
    }

    fn record_coalesced_batch(&mut self, packet_count: u32) {
        self.coalesced_batch_count += 1;
        self.coalesced_packet_total += packet_count as u64;
    }
}

/// PS/2 mouse packet state machine
#[derive(Clone, Copy, PartialEq)]
enum PacketState {
    WaitingByte0,
    WaitingByte1,
    WaitingByte2,
}

/// Mouse state tracker
struct MouseState {
    clickpad: Option<Clickpad>,
    #[cfg(feature = "input-diagnostics")]
    trace: sunlight_ipc::input_diag::Budget,
    #[cfg(feature = "input-diagnostics")]
    trace_sequence: u64,
    packet_state: PacketState,
    byte0: u8,
    byte1: u8,
    x_fp: i32,
    y_fp: i32,
    screen_width: i32,
    screen_height: i32,
    tuning: profile::PointerTuning,
    diagnostics: MouseDiagnostics,
    tty_timeout_count: u64,
    raw_buttons: u8,
    last_report_buttons: u8,
}

impl MouseState {
    fn new(width: i32, height: i32, clickpad: bool) -> Self {
        let active = select_profile();
        log_profile_startup(active);
        Self {
            clickpad: clickpad.then(Clickpad::default),
            #[cfg(feature = "input-diagnostics")]
            trace: Default::default(),
            #[cfg(feature = "input-diagnostics")]
            trace_sequence: 0,
            packet_state: PacketState::WaitingByte0,
            byte0: 0,
            byte1: 0,
            x_fp: (width / 2).max(0) << FP_SHIFT,
            y_fp: (height / 2).max(0) << FP_SHIFT,
            screen_width: width,
            screen_height: height,
            tuning: active.tuning(),
            diagnostics: MouseDiagnostics::new(),
            tty_timeout_count: 0,
            raw_buttons: 0,
            last_report_buttons: 0,
        }
    }

    fn process_byte(&mut self, byte: u8) -> [Option<Report>; 2] {
        if let Some(clickpad) = &mut self.clickpad {
            let time = sunlight_ipc::monotonic_millis();
            #[cfg(feature = "input-diagnostics")]
            let before = clickpad.trace_state();
            let reports = clickpad.push(byte, time);
            #[cfg(feature = "input-diagnostics")]
            {
                let after = clickpad.trace_state();
                let resync = before.0 == 3 && byte & 0xc0 != 0xc0;
                let discarded = resync || (before.0 == 0 && after.0 == 0);
                if after.0 == 0 || discarded {
                    self.trace_sequence += 1;
                    if self.trace.allow(time, 96) {
                        trace_packet(self.trace_sequence, time, byte, before, after, reports, discarded);
                    }
                }
            }
            return reports;
        }
        [self.process_relative_byte(byte), None]
    }

    fn process_relative_byte(&mut self, byte: u8) -> Option<Report> {
        match self.packet_state {
            PacketState::WaitingByte0 => {
                if byte & 0x08 == 0 {
                    self.diagnostics.dropped_packet_count += 1;
                    return None;
                }
                self.byte0 = byte;
                self.packet_state = PacketState::WaitingByte1;
                None
            }
            PacketState::WaitingByte1 => {
                self.byte1 = byte;
                self.packet_state = PacketState::WaitingByte2;
                None
            }
            PacketState::WaitingByte2 => {
                self.packet_state = PacketState::WaitingByte0;
                let flags = self.byte0;
                if flags & 0xc0 != 0 {
                    self.diagnostics.dropped_packet_count += 1;
                    return None;
                }
                let (dx, dy) = decode_relative_axes(flags, self.byte1, byte, self.tuning.invert_y);
                Some(Report {
                    dx,
                    dy,
                    buttons: flags & 7,
                })
            }
        }
    }

    fn record_report(&mut self, report: Report) {
        let (clamped, accel_fast) = self.apply_motion(i32::from(report.dx), i32::from(report.dy));
        self.diagnostics
            .record_motion(report.dx, report.dy, clamped, accel_fast);
        if MOUSE_DEBUG && self.raw_buttons != report.buttons {
            syscall::debug_log("[MOUSE-BUTTON] buttons=");
            syscall::debug_log_byte(report.buttons);
            syscall::debug_log("\n");
        }
        self.raw_buttons = report.buttons;
    }

    fn apply_motion(&mut self, dx: i32, dy: i32) -> (bool, bool) {
        let magnitude = dx.abs().saturating_add(dy.abs());
        let t = &self.tuning;
        let (zone_fp, accel_fast) = if magnitude <= t.precise_max_magnitude {
            (t.low_speed_scale_fp, false)
        } else if magnitude <= t.normal_max_magnitude {
            (t.medium_accel_fp, false)
        } else {
            (t.max_accel_fp, true)
        };
        let gain_fp = ((t.base_sensitivity_fp as i64) * (zone_fp as i64)) >> FP_SHIFT;
        self.x_fp += (dx as i64 * gain_fp) as i32;
        self.y_fp += (dy as i64 * gain_fp) as i32;
        let clamped = self.sync_clamp();
        (clamped, accel_fast)
    }

    fn cursor_x(&self) -> i32 {
        self.x_fp >> FP_SHIFT
    }

    fn cursor_y(&self) -> i32 {
        self.y_fp >> FP_SHIFT
    }

    fn sync_clamp(&mut self) -> bool {
        let before_x = self.x_fp;
        let before_y = self.y_fp;
        self.x_fp = self
            .x_fp
            .clamp(0, ((self.screen_width - 1).max(0)) << FP_SHIFT);
        self.y_fp = self
            .y_fp
            .clamp(0, ((self.screen_height - 1).max(0)) << FP_SHIFT);
        self.x_fp != before_x || self.y_fp != before_y
    }

    fn set_screen_size(&mut self, width: i32, height: i32) {
        if width <= 0 || height <= 0 {
            return;
        }
        if self.screen_width == width && self.screen_height == height {
            return;
        }
        self.screen_width = width;
        self.screen_height = height;
        let _ = self.sync_clamp();
        syscall::debug_log("[MOUSE] screen bounds updated to ");
        syscall::debug_log_i32(width);
        syscall::debug_log("x");
        syscall::debug_log_i32(height);
        syscall::debug_log("\n");
    }

    fn update_kernel_drop_count(&mut self) {
        let mut stats = [0u64; 3];
        if syscall::mouse_get_stats(&mut stats) {
            self.diagnostics.kernel_raw_drop_count = stats[1];
        }
    }

    fn maybe_log_diagnostics(&mut self) {
        if !MOUSE_DEBUG
            || self.diagnostics.ps2_packet_count == 0
            || self.diagnostics.ps2_packet_count % DIAG_LOG_INTERVAL != 0
        {
            return;
        }
        self.update_kernel_drop_count();
        let d = &self.diagnostics;
        syscall::debug_log("[MOUSE] stats ps2=");
        syscall::debug_log_u64(d.ps2_packet_count);
        syscall::debug_log(" batches=");
        syscall::debug_log_u64(d.coalesced_batch_count);
        syscall::debug_log(" batch_packets=");
        syscall::debug_log_u64(d.coalesced_packet_total);
        syscall::debug_log(" forwarded=");
        syscall::debug_log_u64(d.forwarded_reports);
        syscall::debug_log(" accel_fast=");
        syscall::debug_log_u64(d.accel_fast_count);
        syscall::debug_log(" clamped=");
        syscall::debug_log_u64(d.clamped_motion_count);
        syscall::debug_log(" dropped=");
        syscall::debug_log_u64(d.dropped_packet_count);
        syscall::debug_log(" kern_drop=");
        syscall::debug_log_u64(d.kernel_raw_drop_count);
        syscall::debug_log(" dx=[");
        syscall::debug_log_i16(d.raw_dx_min);
        syscall::debug_log("..");
        syscall::debug_log_i16(d.raw_dx_max);
        syscall::debug_log("] dy=[");
        syscall::debug_log_i16(d.raw_dy_min);
        syscall::debug_log("..");
        syscall::debug_log_i16(d.raw_dy_max);
        syscall::debug_log("] pos=");
        syscall::debug_log_i32(self.cursor_x());
        syscall::debug_log(",");
        syscall::debug_log_i32(self.cursor_y());
        syscall::debug_log("\n");
    }
}

#[derive(Clone, Copy)]
struct PendingMotionBatch {
    dx: i32,
    dy: i32,
    buttons: u8,
    packet_count: u32,
}

impl PendingMotionBatch {
    fn from_event(event: Report) -> Self {
        Self {
            dx: event.dx as i32,
            dy: event.dy as i32,
            buttons: event.buttons,
            packet_count: 1,
        }
    }

    fn absorb(&mut self, event: Report) {
        self.dx = self.dx.saturating_add(event.dx as i32);
        self.dy = self.dy.saturating_add(event.dy as i32);
        self.packet_count = self.packet_count.saturating_add(1);
    }
}

/// Syscall wrappers for mouse-specific operations
mod syscall {
    const SYS_MOUSE_INIT: u64 = 116;
    const SYS_MOUSE_REGISTER: u64 = 114;
    const SYS_MOUSE_POP_BYTE: u64 = 115;
    const SYS_MOUSE_GET_STATS: u64 = 125;
    const SYS_DEBUG_LOG: u64 = 99;

    pub fn mouse_init() -> Option<bool> {
        let ret: u64;
        unsafe {
            core::arch::asm!(
                "syscall",
                inlateout("rax") SYS_MOUSE_INIT => ret,
                lateout("rcx") _, lateout("r11") _,
                options(nostack)
            );
        }
        match ret {
            0 => Some(false), // Relative PS/2 packets
            1 => Some(true),  // Synaptics absolute ClickPad packets
            _ => None,
        }
    }

    pub fn mouse_register(endpoint_token: u64) {
        unsafe {
            core::arch::asm!(
                "syscall",
                inlateout("rax") SYS_MOUSE_REGISTER => _,
                in("rdi") endpoint_token,
                lateout("rcx") _, lateout("r11") _,
                options(nostack)
            );
        }
    }

    pub fn mouse_pop_byte() -> Option<u8> {
        let ret: u64;
        unsafe {
            core::arch::asm!(
                "syscall",
                inlateout("rax") SYS_MOUSE_POP_BYTE => ret,
                lateout("rcx") _, lateout("r11") _,
                options(nostack)
            );
        }
        if ret == u64::MAX {
            None
        } else {
            Some(ret as u8)
        }
    }

    pub fn mouse_get_stats(stats: &mut [u64; 3]) -> bool {
        let ret: u64;
        unsafe {
            core::arch::asm!(
                "syscall",
                inlateout("rax") SYS_MOUSE_GET_STATS => ret,
                in("rdi") stats.as_mut_ptr() as u64,
                lateout("rcx") _, lateout("r11") _,
                options(nostack)
            );
        }
        ret == 0
    }

    pub fn debug_log(msg: &str) {
        unsafe {
            core::arch::asm!(
                "syscall",
                inlateout("rax") SYS_DEBUG_LOG => _,
                in("rdi") msg.as_ptr() as u64,
                in("rsi") msg.len() as u64,
                lateout("rcx") _, lateout("r11") _,
                options(nostack)
            );
        }
    }

    pub fn debug_log_byte(v: u8) {
        let hex = b"0123456789ABCDEF";
        let buf = [b'0', b'x', hex[(v >> 4) as usize], hex[(v & 0xF) as usize]];
        let s = unsafe { core::str::from_utf8_unchecked(&buf) };
        debug_log(s);
    }

    pub fn debug_log_i16(v: i16) {
        let mut buf = [0u8; 7];
        let (neg, mut n) = if v < 0 {
            (true, (-(v as i32)) as u32)
        } else {
            (false, v as u32)
        };
        let mut i = 7usize;
        loop {
            i -= 1;
            buf[i] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        if neg {
            i -= 1;
            buf[i] = b'-';
        }
        let s = unsafe { core::str::from_utf8_unchecked(&buf[i..]) };
        debug_log(s);
    }

    pub fn debug_log_i32(v: i32) {
        if v < 0 {
            debug_log("-");
            debug_log_u64((-(v as i64)) as u64);
        } else {
            debug_log_u64(v as u64);
        }
    }

    pub fn debug_log_u64(v: u64) {
        let mut buf = [0u8; 20];
        let mut n = v;
        let mut i = buf.len();
        loop {
            i -= 1;
            buf[i] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        let s = unsafe { core::str::from_utf8_unchecked(&buf[i..]) };
        debug_log(s);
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
        syscall::debug_log("[MOUSE] deviced unavailable; continuing without registration\n");
        return;
    };
    let meta = (DriverKind::Mouse as u64) | ((state as u64) << 16);
    let caps = DriverCaps::INPUT | DriverCaps::POINTER | DriverCaps::RELATIVE_MOTION;
    let msg = IpcMsg::with_label(DevicedMsg::REGISTER_DRIVER)
        .word(0, pack_short_name("mouse"))
        .word(1, getpid())
        .word(2, meta)
        .word(3, caps);
    match ipc_call_timeout(cap, msg, 20) {
        Ok(reply) if reply.label == DevicedMsg::REPLY => {
            syscall::debug_log("[MOUSE] registered with deviced\n");
        }
        _ => syscall::debug_log("[MOUSE] deviced registration failed; continuing\n"),
    }
}

fn request_priority_boost(boosted: &mut bool) {
    if *boosted {
        return;
    }

    let Some(niced) = nameserver_lookup("niced") else {
        return;
    };

    let msg = IpcMsg::with_label(NICED_SET_NICE)
        .word(0, getpid())
        .word(1, MOUSE_INPUT_NICE as i64 as u64);
    match ipc_call_timeout(niced, msg, 50) {
        Ok(reply) if reply.label == NICED_REPLY => {
            *boosted = true;
            syscall::debug_log("[MOUSE] boosted to critical scheduler priority via niced\n");
        }
        _ => {}
    }
}

fn log_profile_startup(p: profile::PointerProfile) {
    let t = p.tuning();
    syscall::debug_log("[MOUSE] pointer profile=");
    syscall::debug_log(p.name());
    syscall::debug_log(" invert_y=");
    syscall::debug_log(if t.invert_y { "yes" } else { "no" });
    syscall::debug_log(" base_sens=");
    syscall::debug_log_i32(t.base_sensitivity_fp);
    syscall::debug_log("/65536 precise_zone<=");
    syscall::debug_log_i32(t.precise_max_magnitude);
    syscall::debug_log(" normal_zone<=");
    syscall::debug_log_i32(t.normal_max_magnitude);
    syscall::debug_log(" low_gain=");
    syscall::debug_log_i32(t.low_speed_scale_fp);
    syscall::debug_log("/65536 mid_gain=");
    syscall::debug_log_i32(t.medium_accel_fp);
    syscall::debug_log("/65536 max_gain=");
    syscall::debug_log_i32(t.max_accel_fp);
    syscall::debug_log("/65536\n");
}

#[cfg(feature = "input-diagnostics")]
fn trace_packet(
    sequence: u64,
    time: u64,
    byte: u8,
    (previous_len, previous_packet, previous): (usize, [u8; 6], u8),
    (len, packet, current): (usize, [u8; 6], u8),
    reports: [Option<Report>; 2],
    discarded: bool,
) {
    use core::fmt::Write;
    let mut line = sunlight_ipc::input_diag::Line::new();
    let _ = write!(line, "[SYNAPTICS] RAW {sequence} {time} ");
    if discarded {
        for byte in &previous_packet[..previous_len] {
            let _ = write!(line, "{byte:02x}");
        }
        // A valid first header that replaced a bad fourth byte will appear
        // in the next record, so replay sees each input byte exactly once.
        if len == 0 {
            let _ = write!(line, "{byte:02x}");
        }
    } else {
        for byte in packet {
            let _ = write!(line, "{byte:02x}");
        }
    }
    for report in reports {
        match report {
            Some(r) => { let _ = write!(line, " {},{},{}", r.dx, r.dy, r.buttons); }
            None => { let _ = write!(line, " -"); }
        }
    }
    let _ = write!(line, " s={previous_len}>{len} b={previous}>{current}");
    if !discarded {
        let [first, second, z, fourth, fifth, sixth] = packet;
        let stick = first & 0xfc == 0x84 && fourth & 0xcc == 0xc4;
        let w = ((first & 0x30) >> 2) | ((first & 4) >> 1) | ((fourth & 4) >> 2);
        let x = (u16::from(fourth & 0x10) << 8) | (u16::from(second & 15) << 8) | u16::from(fifth);
        let y = (u16::from(fourth & 0x20) << 7) | (u16::from(second & 0xf0) << 4) | u16::from(sixth);
        let _ = write!(line, " pt={} x={x} y={y} z={z} w={w}", u8::from(stick));
    }
    syscall::debug_log(line.as_str());
}

fn clamp_i32_to_i16(v: i32) -> i16 {
    v.clamp(i16::MIN as i32, i16::MAX as i32) as i16
}

fn flush_motion_batch(
    batch: &mut Option<PendingMotionBatch>,
    tty_token: sunlight_ipc::CapabilityToken,
    mouse_state: &mut MouseState,
    next_generation: &mut u32,
) {
    let Some(batch) = batch.take() else {
        return;
    };

    mouse_state
        .diagnostics
        .record_coalesced_batch(batch.packet_count);

    let report = PointerReport::new(
        clamp_i32_to_i16(batch.dx),
        clamp_i32_to_i16(batch.dy),
        batch.buttons,
    );
    let generation = *next_generation;
    // A timeout can leave the report accepted downstream. Each new report
    // needs its own generation so display does not discard the next edge.
    *next_generation = generation.wrapping_add(1).max(1);
    let metadata = (batch.packet_count as u64) | ((generation as u64) << 32);
    let button_edge =
        core::mem::replace(&mut mouse_state.last_report_buttons, batch.buttons) != batch.buttons;
    let msg = IpcMsg::with_label(MouseMsg::RAW_MOTION)
        .word(0, report.pack())
        .word(1, metadata)
        .word(
            2,
            if button_edge {
                MouseMsg::BUTTON_EDGE
            } else {
                0
            },
        );
    let timeout = if button_edge {
        // Include the router's bounded display lookup in the caller's budget.
        MouseMsg::BUTTON_ROUTE_TIMEOUT_MS + 2 * INPUT_FORWARD_TIMEOUT_MS
    } else {
        INPUT_FORWARD_TIMEOUT_MS
    };
    if ipc_call_timeout(tty_token, msg, timeout).is_ok() {
        mouse_state.diagnostics.forwarded_reports += 1;
    } else {
        mouse_state.tty_timeout_count = mouse_state.tty_timeout_count.saturating_add(1);
        if mouse_state.tty_timeout_count == 1
            || mouse_state.tty_timeout_count % TIMEOUT_LOG_INTERVAL == 0
        {
            syscall::debug_log("[MOUSE] tty input-router timeout count=");
            syscall::debug_log_i32(mouse_state.tty_timeout_count as i32);
            syscall::debug_log("\n");
        }
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    syscall::debug_log("[MOUSE] PANIC\n");
    ProcessExit::exit(101);
}

#[no_mangle]
pub extern "C" fn _start() -> ! {
    syscall::debug_log("[MOUSE] sunlight-mouse starting\n");

    // Phase 1: Initialize PS/2 mouse hardware
    let Some(clickpad) = syscall::mouse_init() else {
        register_with_deviced(DriverState::Failed);
        syscall::debug_log("[MOUSE] FATAL: Hardware initialization failed; exiting driver\n");
        ProcessExit::exit(1);
    };

    // Create IPC endpoint and register with nameserver
    let my_endpoint = endpoint_create();
    nameserver_register("mouse_driver", my_endpoint);
    syscall::mouse_register(my_endpoint.0);
    syscall::debug_log("[MOUSE] registered with kernel IRQ12 router\n");
    register_with_deviced(DriverState::Ready);

    // Lookup tty_server capability (for legacy TUI)
    let tty_token = loop {
        if let Some(t) = nameserver_lookup("tty") {
            break t;
        }
        process_yield();
    };

    // Also lookup display_server for the new graphical stack (Phase 3+).
    // Display may start later (e.g. on Desktop login), so we do a lazy lookup
    // on first use and cache the result.
    let mut display_token: Option<sunlight_ipc::CapabilityToken> = None;
    let mut priority_boosted = false;
    let mut next_motion_generation = 1u32;

    syscall::debug_log("[MOUSE] found tty, ready to process mouse events\n");

    let fallback = DisplayMetrics::safe_fallback();
    let mut mouse_state = MouseState::new(
        fallback.width_px as i32,
        fallback.height_px as i32,
        clickpad,
    );
    let mut next_screen_bounds_refresh_ms = 0u64;

    loop {
        request_priority_boost(&mut priority_boosted);
        let now = sunlight_ipc::monotonic_millis();
        if now >= next_screen_bounds_refresh_ms {
            next_screen_bounds_refresh_ms = now.saturating_add(1000);
            if display_token.is_none() {
                display_token = nameserver_lookup("display_server");
            }
            if let Some(ep) = display_token {
                if let Some(metrics) = query_display_metrics(ep) {
                    mouse_state.set_screen_size(metrics.width_px as i32, metrics.height_px as i32);
                } else {
                    display_token = None;
                }
            }
        }
        let mut pending_batch: Option<PendingMotionBatch> = None;

        while let Some(byte) = syscall::mouse_pop_byte() {
            for event in mouse_state.process_byte(byte).into_iter().flatten() {
                mouse_state.record_report(event);
                mouse_state.maybe_log_diagnostics();
                let buttons = event.buttons;

                match pending_batch.as_mut() {
                    Some(batch) if batch.buttons == buttons => batch.absorb(event),
                    Some(_) => {
                        flush_motion_batch(
                            &mut pending_batch,
                            tty_token,
                            &mut mouse_state,
                            &mut next_motion_generation,
                        );
                        pending_batch = Some(PendingMotionBatch::from_event(event));
                    }
                    None => {
                        pending_batch = Some(PendingMotionBatch::from_event(event));
                    }
                }
            }
        }

        flush_motion_batch(
            &mut pending_batch,
            tty_token,
            &mut mouse_state,
            &mut next_motion_generation,
        );

        let _ = sunlight_ipc::ipc_recv_timeout(my_endpoint, 1000);
    }
}
