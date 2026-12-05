extern crate alloc;
use core::fmt::{self, Write};
use sunlight_ipc::{
    debug_log, monotonic_millis, process_yield, sgp::SgpMsg, ProcessExit, SunlightSyscall,
};
use sunlight_libc::{close, mman, sys, write, Fd};
use sunlight_ui::{theme::Color, Window, WindowConfig, WindowDecoration, WindowEvent};

use crate::desktop;
#[path = "region.rs"]
mod region;
use region::{Region, Surface};
#[path = "seat.rs"]
mod seat;
use seat::Seat;
#[path = "geometry.rs"]
mod geometry;
use geometry::{Geometry, WindowGeometry};

const WIDTH: usize = 256;
const HEIGHT: usize = 160;
const TITLE: &str = "HeliosWL";
const SHM_LIMIT: usize = 1024 * 1024;
const BUFFER_LIMIT: usize = 4;
const CONNECTION_SHM_LIMIT: usize = BUFFER_LIMIT * SHM_LIMIT;
const GLOBALS: &[&[u8]] = &[
    b"wl_compositor",
    b"wl_shm",
    b"xdg_wm_base",
    b"wl_seat",
];

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    debug_log("[WL-FIXTURE] panic\n");
    ProcessExit::exit(1)
}

struct Log {
    bytes: [u8; 128],
    len: usize,
}

impl Write for Log {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        let end = self.len + value.len();
        self.bytes
            .get_mut(self.len..end)
            .ok_or(fmt::Error)?
            .copy_from_slice(value.as_bytes());
        self.len = end;
        Ok(())
    }
}

pub(crate) fn log(args: fmt::Arguments<'_>) {
    let mut log = Log {
        bytes: [0; 128],
        len: 0,
    };
    if log.write_fmt(args).is_ok() {
        debug_log(core::str::from_utf8(&log.bytes[..log.len]).unwrap());
    }
}

pub(crate) struct Descriptor(pub(crate) i32);
impl Drop for Descriptor {
    fn drop(&mut self) {
        let _ = close(Fd(self.0 as u32));
    }
}

struct Message {
    bytes: [u8; 128],
    len: usize,
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn receive(
    stream: &Descriptor,
    pending_right: &mut Option<(usize, Descriptor)>,
    mut service_windows: impl FnMut() -> Result<bool, &'static str>,
) -> Result<Option<Message>, &'static str> {
    let mut msg = Message {
        bytes: [0; 128],
        len: 0,
    };
    let mut target = 8;
    while msg.len < target {
        let active = service_windows()?;
        let mut fds = [sunlight_libc::PollFd { fd: stream.0, events: 1, revents: 0 }];
        if sunlight_libc::poll(&mut fds, if active { 16 } else { -1 })
            .map_err(|_| "stream poll")? == 0
        {
            continue;
        }
        let result = unsafe {
            sys::syscall3(
                sys::SYS_READ,
                stream.0 as u64,
                msg.bytes[msg.len..].as_mut_ptr() as u64,
                (target - msg.len) as u64,
            )
        } as i64;
        match result {
            0 if msg.len == 0 => return Ok(None),
            0 => return Err("partial request at EOF"),
            -2 => process_yield(),
            -95 => {
                let right = unsafe {
                    sys::syscall1(SunlightSyscall::NativeUnixRecvFd as u64, stream.0 as u64)
                };
                if (right as i64) < 0 {
                    return Err("SCM_RIGHTS receive");
                }
                let fd = Descriptor(right as i32);
                let byte = (right >> 32) as u8;
                if pending_right.is_some() {
                    return Err("second unconsumed FD");
                }
                // libwayland can send several requests with the descriptor on
                // the first byte of the batch. The next FD-bearing request
                // consumes it in protocol order.
                *pending_right = Some((msg.len, fd));
                msg.bytes[msg.len] = byte;
                msg.len += 1;
            }
            count if count > 0 && count as usize <= target - msg.len => msg.len += count as usize,
            _ => return Err("stream read"),
        }
        if msg.len == 8 {
            target = (word(&msg.bytes, 4) >> 16) as usize;
            if !(8..=msg.bytes.len()).contains(&target) || target % 4 != 0 {
                return Err("request size");
            }
        }
    }
    Ok(Some(msg))
}

fn event(stream: &Descriptor, id: u32, opcode: u32, args: &[u32]) -> Result<(), &'static str> {
    let len = 8 + args.len() * 4;
    let mut bytes = [0; 8 + 131 * 4];
    for (chunk, value) in bytes.chunks_exact_mut(4).zip(
        [id, ((len as u32) << 16) | opcode]
            .into_iter()
            .chain(args.iter().copied()),
    ) {
        chunk.copy_from_slice(&value.to_le_bytes());
    }
    write_event_bytes(stream, &bytes[..len])
}

fn write_event_bytes(stream: &Descriptor, bytes: &[u8]) -> Result<(), &'static str> {
    let mut sent = 0;
    while sent < bytes.len() {
        let count = write(Fd(stream.0 as u32), &bytes[sent..]).map_err(|errno| {
            log(format_args!("[WAYLAND] event write failed errno={} sent={sent}\n", errno as i32));
            "event write"
        })?;
        if count == 0 {
            return Err("event write zero");
        }
        sent += count;
    }
    Ok(())
}

fn advertise(stream: &Descriptor, seat: bool) -> Result<(), &'static str> {
    for (index, interface) in GLOBALS.iter().enumerate() {
        if index == 3 && !seat { break; }
        let mut args = [0; 8];
        args[0] = index as u32 + 1;
        args[1] = interface.len() as u32 + 1;
        for (offset, byte) in interface.iter().enumerate() {
            args[2 + offset / 4] |= (*byte as u32) << (8 * (offset % 4));
        }
        let version = 2 + (interface.len() + 1).div_ceil(4);
        args[version] = 1;
        event(stream, 2, 0, &args[..=version])?;
    }
    Ok(())
}

struct Pool {
    addr: *mut u8,
    len: usize,
}

impl Pool {
    fn map(fd: Descriptor, len: usize) -> Result<Self, &'static str> {
        if !(1..=SHM_LIMIT).contains(&len) {
            return Err("invalid pool size");
        }
        let addr = unsafe {
            sys::syscall6(
                sys::SYS_MMAP,
                0,
                len as u64,
                mman::PROT_READ as u64,
                mman::MAP_SHARED as u64,
                fd.0 as u64,
                0,
            )
        };
        if addr == 0 || (addr as i64) < 0 {
            return Err("pool exceeds backing or cannot be mapped");
        }
        Ok(Self {
            addr: addr as *mut u8,
            len,
        })
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        if mman::munmap(self.addr, self.len).is_err() {
            debug_log("[WL-FIXTURE] unmap failed\n");
        }
    }
}

#[derive(Clone, Copy)]
struct Buffer {
    id: u32,
    pool_slot: usize,
    layout: Option<(usize, usize, usize, usize)>,
}

fn layout(bytes: &[u8], pool_len: usize) -> Option<(usize, usize, usize, usize)> {
    let offset = usize::try_from(word(bytes, 12) as i32).ok()?;
    let stride = usize::try_from(word(bytes, 24) as i32).ok()?;
    let width = usize::try_from(word(bytes, 16) as i32).ok()?;
    let height = usize::try_from(word(bytes, 20) as i32).ok()?;
    let row = width.checked_mul(4)?;
    if !(1..=8192).contains(&width) || !(1..=8192).contains(&height)
        || word(bytes, 28) > 1 || stride < row
    {
        return None;
    }
    let end = offset
        .checked_add((height - 1).checked_mul(stride)?)?
        .checked_add(row)?;
    (end <= pool_len).then_some((offset, stride, width, height))
}

fn claim_object(objects: &mut u32, id: u32) -> Result<u32, &'static str> {
    if !(2..32).contains(&id) || *objects & (1 << id) != 0 {
        return Err("invalid object ID");
    }
    *objects |= 1 << id;
    Ok(id)
}

#[derive(Default)]
enum Attachment {
    #[default]
    Unchanged,
    Detach,
    Attach(Buffer),
}

#[derive(Default)]
struct ShellSurface {
    xdg: u32,
    top: u32,
    pending_hints: sunlight_ipc::sgp::SizeHints,
    current_hints: sunlight_ipc::sgp::SizeHints,
    title: Option<alloc::string::String>,
    app_id: Option<alloc::string::String>,
    serial: u32,
    resize_target: Option<[u32; 2]>,
    configured_size: Option<[u32; 2]>,
    close_sent: bool,
    acked: bool,
    pending: Attachment,
    callback: Option<u32>,
    window: Option<Window>,
    geometry: WindowGeometry,
    presented_geometry: Option<Geometry>,
    pixels: alloc::vec::Vec<u32>,
    bounds: Option<[i32; 2]>,
}

fn serial(next: &mut u32) -> u32 {
    let serial = *next;
    *next = serial.wrapping_add(1).max(1);
    serial
}

fn configure(
    stream: &Descriptor,
    shell: &mut ShellSurface,
    next_serial: &mut u32,
    size: [u32; 2],
) -> Result<(), &'static str> {
    let [width, height] = size;
    let serial = serial(next_serial);
    event(stream, shell.top, 0, &[width, height, 0])?;
    event(stream, shell.xdg, 0, &[serial])?;
    shell.serial = serial;
    log(format_args!("[WL-FIXTURE] configure serial={serial} top={} size={width}x{height}\n", shell.top));
    Ok(())
}

fn service_windows(
    stream: &Descriptor,
    shells: &mut [ShellSurface],
    seat: &mut Seat,
    next_serial: &mut u32,
) -> Result<bool, &'static str> {
    let mut active = false;
    for (surface, shell) in shells.iter_mut().enumerate() {
        let Some(window) = &mut shell.window else { continue };
        active = true;
        let words = window.poll_window_snapshot();
        if !window.is_valid() {
            seat.leave(stream, surface as u32, next_serial)?;
            shell.close_sent = true;
            shell.window = None;
            continue;
        }
        if let Some(words) = words {
            if words[3] & SgpMsg::EVENT_FLAG_CLOSE_REQUESTED != 0 {
                event(stream, shell.top, 1, &[])?;
                log(format_args!("[WAYLAND] close sent top={}\n", shell.top));
            }
            if let Some(geometry) = shell.presented_geometry {
                seat.snapshot(stream, surface as u32, geometry, words, next_serial)?;
            }
        }
        if let Some(WindowEvent::Resized { width, height }) = window.take_window_event() {
            shell.resize_target = Some([width, height]);
        }
        if let Some(size) = shell.resize_target {
            // Coalesce native changes while the last configure awaits its ack.
            if shell.serial == 0 && shell.configured_size != Some(size) {
                configure(stream, shell, next_serial, size)?;
                shell.configured_size = Some(size);
            }
        }
    }
    Ok(active)
}

fn invalid_geometry(stream: &Descriptor, id: u32) -> Result<(), &'static str> {
    event(stream, 1, 0, &[id, 5, 5, u32::from_le_bytes(*b"size"), 0])?;
    Err("xdg_surface invalid_size")
}

fn invalid_size(stream: &Descriptor, top: u32) -> Result<(), &'static str> {
    // wl_display.error(top, xdg_toplevel.error.invalid_size, "size")
    event(stream, 1, 0, &[top, 2, 5, u32::from_le_bytes(*b"size"), 0])?;
    Err("xdg_toplevel invalid_size")
}

pub(crate) fn serve(stream: &Descriptor, fixture: bool) -> Result<(), &'static str> {
    let mut registry = false;
    let mut synced = false;
    let mut objects = 0;
    let mut bound = [0; GLOBALS.len()];
    #[cfg(feature = "pointer-fixture")]
    let mut pointer_id = 0;
    #[cfg(feature = "pointer-fixture")]
    let mut click_sent = false;
    let mut shells: [ShellSurface; 32] = core::array::from_fn(|_| Default::default());
    let mut next_serial = 1u32;
    let mut seat = Seat::default();
    let has_seat = !fixture || cfg!(feature = "pointer-fixture");
    #[cfg(feature = "pointer-fixture")]
    let mut presented_surface = 0;
    let mut regions: [Option<Region>; 32] = core::array::from_fn(|_| None);
    let mut surfaces: [Option<Surface>; 32] = core::array::from_fn(|_| None);
    let mut pools: [Option<(u32, Pool)>; BUFFER_LIMIT] = core::array::from_fn(|_| None);
    let mut buffers = [None::<Buffer>; BUFFER_LIMIT];
    let mut pending_right = None;
    let mut frame = 0;
    let mut next_poll = 0;
    let mut active_windows = false;
    let result = (|| {
        while let Some(msg) = receive(stream, &mut pending_right, || {
            let now = monotonic_millis();
            if !fixture && now >= next_poll {
                active_windows = service_windows(stream, &mut shells, &mut seat, &mut next_serial)?;
                next_poll = now.saturating_add(16);
            }
            Ok(active_windows)
        })? {
            let bytes = &msg.bytes[..msg.len];
            let id = word(bytes, 0);
            let opcode = word(bytes, 4) & 0xffff;
            if id == 0 { return Err("null object"); }
            let surface_id = if surfaces.get(id as usize).is_some_and(Option::is_some) {
                id
            } else {
                shells.iter().position(|shell| shell.xdg == id || shell.top == id).unwrap_or(0) as u32
            };
            let has_xdg_surfaces = shells.iter().any(|role| role.xdg != 0);
            let shell = &mut shells[surface_id as usize];
            let xdg_id = shell.xdg;
            let toplevel_id = shell.top;
            let pool_slot = pools.iter().position(|pool| {
                pool.as_ref().is_some_and(|(pool_id, _)| *pool_id == id)
            });
            match (id, opcode, msg.len) {
                (1, 1, 12) if !registry && word(bytes, 8) == 2 => {
                    claim_object(&mut objects, 2)?;
                    advertise(stream, has_seat)?;
                    debug_log("[WL-FIXTURE] advertised globals registry=2\n");
                    registry = true;
                }
                (1, 0, 12) if registry && !synced && bound == [0; GLOBALS.len()] => {
                    let sync_id = claim_object(&mut objects, word(bytes, 8))?;
                    event(stream, sync_id, 0, &[0])?;
                    event(stream, 1, 1, &[sync_id])?;
                    objects &= !(1 << sync_id);
                    synced = true;
                    log(format_args!("[WL-FIXTURE] registry sync callback={sync_id}\n"));
                }
                #[cfg(feature = "pointer-fixture")]
                (1, 0, 12) if frame == 1 && pointer_id != 0 && !click_sent => {
                    let sync_id = claim_object(&mut objects, word(bytes, 8))?;
                    let time = monotonic_millis() as u32;
                    event(stream, pointer_id, 0, &[2, presented_surface, 64 << 8, 112 << 8])?;
                    event(stream, pointer_id, 3, &[3, time, 0x110, 1])?;
                    event(stream, pointer_id, 3, &[4, time, 0x110, 0])?;
                    event(stream, sync_id, 0, &[4])?;
                    event(stream, 1, 1, &[sync_id])?;
                    objects &= !(1 << sync_id);
                    click_sent = true;
                    log(format_args!(
                        "[WL-FIXTURE] click surface={presented_surface} x=64 y=112 button=272 state=1 serial=3\n"
                    ));
                }
                (1, 0, 12) if synced => {
                    let sync = claim_object(&mut objects, word(bytes, 8))?;
                    event(stream, sync, 0, &[0])?;
                    event(stream, 1, 1, &[sync])?;
                    objects &= !(1 << sync);
                    if option_env!("SUNLIGHT_WAYLAND_CENSUS") == Some("1") && !fixture {
                        log(format_args!(
                            "[WL-CENSUS] frame={frame} sync={sync} objects={objects:08x} registry={registry} globals={bound:?} seat={}/{}\n",
                            seat.pointer, seat.keyboard
                        ));
                        for (slot, (id, pool)) in pools.iter().enumerate()
                            .filter_map(|(slot, pool)| pool.as_ref().map(|pool| (slot, pool)))
                        {
                            let refs = buffers.iter().flatten().filter(|b| b.pool_slot == slot).count();
                            log(format_args!(
                                "[WL-CENSUS] pool_slot={slot} id={id} map={:p} bytes={} buffer_refs={refs}\n",
                                pool.addr, pool.len
                            ));
                        }
                        for buffer in buffers.iter().flatten() {
                            log(format_args!("[WL-CENSUS] buffer={} pool_slot={}\n", buffer.id, buffer.pool_slot));
                        }
                        for (surface, role) in shells.iter().enumerate() {
                            if surfaces[surface].is_some() {
                                let pending = match role.pending {
                                    Attachment::Unchanged => "unchanged",
                                    Attachment::Detach => "detach",
                                    Attachment::Attach(buffer) => {
                                        log(format_args!("[WL-CENSUS] pending buffer={} pool_slot={}\n",
                                            buffer.id, buffer.pool_slot));
                                        "attach"
                                    }
                                };
                                log(format_args!(
                                    "[WL-CENSUS] surface={surface} xdg={} top={} window={} pending={pending} callback={:?}\n",
                                    role.xdg, role.top, role.window.is_some(), role.callback
                                ));
                            }
                            if regions[surface].is_some() {
                                log(format_args!("[WL-CENSUS] region={surface}\n"));
                            }
                        }
                        log(format_args!("[WL-CENSUS] pending_right={} copied_pixels={} windows={}\n",
                            pending_right.is_some(),
                            shells.iter().map(|role| role.pixels.len()).sum::<usize>(),
                            shells.iter().filter(|role| role.window.is_some()).count()
                        ));
                    }
                }
                (2, 0, len) if registry && len >= 24 => {
                    let index = word(bytes, 8).wrapping_sub(1) as usize;
                    let interface = *GLOBALS.get(index).ok_or("unknown global")?;
                    let version = 16 + ((interface.len() + 1).div_ceil(4) * 4);
                    if (index == 3 && !has_seat) || bound[index] != 0
                        || len != version + 8
                        || word(bytes, 12) as usize != interface.len() + 1
                        || &bytes[16..16 + interface.len()] != interface
                        || bytes[16 + interface.len()] != 0
                        || word(bytes, version) != 1
                    {
                        return Err("invalid registry bind");
                    }
                    bound[index] = claim_object(&mut objects, word(bytes, version + 4))?;
                    if option_env!("SUNLIGHT_QT32_TRACE") == Some("1") {
                        log(format_args!("[WAYLAND] bound global={} object={}\n", index + 1, bound[index]));
                    }
                    if index == 1 {
                        event(stream, bound[1], 0, &[0])?;
                        event(stream, bound[1], 0, &[1])?;
                    }
                    if index == 3 {
                        event(stream, bound[3], 0, &[if fixture { 1 } else { 3 }])?;
                    }
                }
                #[cfg(feature = "pointer-fixture")]
                (id, 0, 12) if id != 0 && id == bound[3] && pointer_id == 0 && fixture => {
                    pointer_id = claim_object(&mut objects, word(bytes, 8))?;
                }
                (id, 0, 12) if !fixture && id == bound[3] && seat.pointer == 0 => {
                    seat.pointer = claim_object(&mut objects, word(bytes, 8))?;
                }
                (id, 1, 12) if !fixture && id == bound[3] && seat.keyboard == 0 => {
                    seat.keyboard = claim_object(&mut objects, word(bytes, 8))?;
                    seat::send_keymap(stream, seat.keyboard)?;
                }
                // Version 1 accepts cursor selection. Native chrome retains
                // its cursor, and client cursor surfaces have no window role.
                (id, 0, 24) if !fixture && id == seat.pointer => {}
                (id, 0, 12) if id != 0 && id == bound[0] => {
                    let surface_id = claim_object(&mut objects, word(bytes, 8))?;
                    surfaces[surface_id as usize] = Some(Surface::default());
                    if option_env!("SUNLIGHT_QT32_TRACE") == Some("1") {
                        log(format_args!("[WAYLAND] created wl_surface={surface_id}\n"));
                    }
                }
                (id, 1, 12) if id != 0 && id == bound[0] => {
                    let new = claim_object(&mut objects, word(bytes, 8))?;
                    regions[new as usize] = Some(Region::default());
                    log(format_args!("[WAYLAND] created wl_region={new}\n"));
                }
                (_, 1 | 2, 24) if regions.get(id as usize).is_some_and(Option::is_some) => {
                    regions[id as usize].as_mut().unwrap().edit(opcode == 1,
                        word(bytes,8) as i32, word(bytes,12) as i32,
                        word(bytes,16) as i32, word(bytes,20) as i32)?;
                }
                (_, 0, 8) if regions.get(id as usize).is_some_and(Option::is_some)
                    || (xdg_id == 0 && surfaces.get(id as usize).is_some_and(Option::is_some)) => {
                    if let Some(callback) = shells[id as usize].callback.take() {
                        objects &= !(1 << callback);
                        event(stream, 1, 1, &[callback])?;
                    }
                    shells[id as usize].pending = Attachment::Unchanged;
                    regions[id as usize] = None;
                    surfaces[id as usize] = None;
                    objects &= !(1 << id);
                    event(stream, 1, 1, &[id])?;
                }
                (_, 4 | 5, 12) if surfaces.get(id as usize).is_some_and(Option::is_some) => {
                    let source = word(bytes, 8);
                    let value = if source == 0 { None } else {
                        Some(regions.get(source as usize).and_then(Option::as_ref)
                            .ok_or("invalid wl_region")?.clone())
                    };
                    let state = &mut surfaces[id as usize].as_mut().unwrap().pending;
                    if opcode == 5 { state.input = value; } else { state.opaque = value.unwrap_or_default(); }
                    log(format_args!("[WAYLAND] surface={id} region={source} assignment={opcode}\n"));
                }
                (_, 6, 8) if xdg_id == 0 && surfaces.get(id as usize).is_some_and(Option::is_some) => {
                    let state = surfaces[id as usize].as_mut().unwrap();
                    state.commit();
                    if let Attachment::Attach(buffer) = core::mem::take(&mut shell.pending) {
                        if buffer.id != 0 { event(stream, buffer.id, 0, &[])?; }
                    }
                    if let Some(callback) = shell.callback.take() {
                        event(stream, callback, 0, &[monotonic_millis() as u32])?;
                        event(stream, 1, 1, &[callback])?;
                        objects &= !(1 << callback);
                    }
                    if option_env!("SUNLIGHT_QT32_TRACE") == Some("1") {
                        let fingerprint = |r: &Region| r.0.iter().flatten().fold(2166136261u32,
                            |h, &v| (h ^ v as u32).wrapping_mul(16777619));
                        log(format_args!("[WAYLAND] committed surface={id} input={:?} opaque={:08x}\n",
                            state.current.input.as_ref().map(fingerprint), fingerprint(&state.current.opaque)));
                    }
                }
                (id, 2, 16)
                    if id == bound[2] && surfaces.get(word(bytes,12) as usize).is_some_and(Option::is_some) =>
                {
                    let shell = &mut shells[word(bytes,12) as usize];
                    if shell.xdg != 0 { return Err("duplicate xdg surface"); }
                    shell.xdg = claim_object(&mut objects, word(bytes, 8))?;
                    log(format_args!("[WAYLAND] created xdg_surface={}\n", shell.xdg));
                }
                (id, 1, 12) if id == xdg_id && shell.top == 0 => {
                    shell.top = claim_object(&mut objects, word(bytes, 8))?;
                    log(format_args!("[WAYLAND] created xdg_toplevel={}\n", shell.top));
                }
                (id, 7 | 8, 16) if id == toplevel_id => {
                    let dims = [word(bytes, 8) as i32, word(bytes, 12) as i32];
                    if dims.iter().any(|&dim| dim < 0) { return invalid_size(stream, id); }
                    if opcode == 8 { shell.pending_hints.min = dims; }
                    else { shell.pending_hints.max = dims; }
                    log(format_args!("[WAYLAND] pending top={id} op={opcode} dims={dims:?} current_min={:?} current_max={:?}\n",
                        shell.current_hints.min, shell.current_hints.max));
                }
                (id, 0, 8) if id == toplevel_id || (id == xdg_id && shell.top == 0) => {
                    seat.leave(stream, surface_id, &mut next_serial)?;
                    let keep_xdg = if id == toplevel_id { xdg_id } else { 0 };
                    *shell = ShellSurface { xdg: keep_xdg, callback: shell.callback.take(), ..Default::default() };
                    objects &= !(1 << id);
                    event(stream, 1, 1, &[id])?;
                    log(format_args!("[WAYLAND] destroyed shell object={id}\n"));
                }
                (id, 6, 8) if id == surface_id && toplevel_id != 0 && shell.serial == 0 && !shell.acked => {
                    if !shell.pending_hints.valid() { return invalid_size(stream, toplevel_id); }
                    shell.current_hints = shell.pending_hints;
                    surfaces[id as usize].as_mut().unwrap().commit();
                    let _ = shell.geometry.commit(None);
                    let hints = shell.current_hints;
                    let width = hints.constrain(0, WIDTH as i32, 1, u16::MAX as i32) as u32;
                    let height = hints.constrain(1, HEIGHT as i32, 1, u16::MAX as i32) as u32;
                    configure(stream, shell, &mut next_serial, [width, height])?;
                }
                (id, 2 | 3, len) if id == toplevel_id && len >= 16 => {
                    let count = word(bytes, 8) as usize;
                    if count == 0 || count > len - 12 || count.next_multiple_of(4) != len - 12
                        || bytes[11 + count] != 0 || bytes[12..11 + count].contains(&0) {
                        return Err("invalid title");
                    }
                    let value = core::str::from_utf8(&bytes[12..11 + count]).map_err(|_| "invalid title")?;
                    if opcode == 2 {
                        shell.title = Some(value.into());
                        if shell.window.as_ref().is_some_and(|window| !window.set_title(value)) {
                            return Err("SGP title");
                        }
                        log(format_args!("[WAYLAND] title={value}\n"));
                    } else {
                        shell.app_id = Some(value.into());
                        log(format_args!("[WAYLAND] app_id={value}\n"));
                    }
                }
                (id, 3, 24) if id == xdg_id && toplevel_id != 0 => {
                    let args = [8, 12, 16, 20].map(|at| word(bytes, at) as i32);
                    log(format_args!("[WAYLAND] geometry request xdg={id} args={args:?}\n"));
                    let Some(rect) = Geometry::new(args) else {
                        return invalid_geometry(stream, id);
                    };
                    shell.geometry.pending = Some(rect);
                }
                (id, 4, 12) if id == xdg_id && shell.serial != 0 && word(bytes, 8) == shell.serial => {
                    shell.acked = true;
                    log(format_args!("[WL-FIXTURE] ack_configure serial={}\n", shell.serial));
                    shell.serial = 0;
                }
                (id, 0, 16) if id != 0 && id == bound[1] => {
                    let (mark, fd) = pending_right.take().ok_or("missing pool FD")?;
                    let len = word(bytes, 12) as usize;
                    let mapped: usize = pools.iter().flatten().map(|(_, pool)| pool.len).sum();
                    if len > CONNECTION_SHM_LIMIT - mapped {
                        return Err("connection pool size limit");
                    }
                    let slot = pools.iter_mut().find(|slot| slot.is_none()).ok_or("pool limit")?;
                    let pool_id = claim_object(&mut objects, word(bytes, 8))?;
                    *slot = Some((pool_id, Pool::map(fd, len)?));
                    log(format_args!(
                        "[WL-FIXTURE] create_pool bytes={len} fd_mark={mark}\n"
                    ));
                }
                (_, 0, 32) if pool_slot.is_some() => {
                    let pool_slot = pool_slot.unwrap();
                    let id = claim_object(&mut objects, word(bytes, 8))?;
                    let slot = buffers
                        .iter_mut()
                        .find(|slot| slot.is_none())
                        .ok_or("buffer limit")?;
                    *slot = Some(Buffer {
                        id,
                        pool_slot,
                        layout: layout(bytes, pools[pool_slot].as_ref().unwrap().1.len),
                    });
                }
                (_, 1, 8) if pool_slot.is_some() => {
                    pools[pool_slot.unwrap()].as_mut().unwrap().0 = 0;
                    objects &= !(1 << id);
                    event(stream, 1, 1, &[id])?;
                    log(format_args!("[WAYLAND] destroyed pool={id}\n"));
                }
                (_, 0, 8) if buffers.iter().flatten().any(|buffer| buffer.id == id) => {
                    let slot = buffers.iter_mut()
                        .find(|slot| slot.is_some_and(|buffer| buffer.id == id)).unwrap();
                    *slot = None;
                    let retire = |surface: &mut ShellSurface| {
                        if let Attachment::Attach(buffer) = &mut surface.pending {
                            if buffer.id == id { buffer.id = 0; }
                        }
                    };
                    retire(shell);
                    for surface in &mut shells { retire(surface); }
                    objects &= !(1 << id);
                    event(stream, 1, 1, &[id])?;
                    log(format_args!("[WAYLAND] destroyed buffer={id}\n"));
                }
                (id, 0, 8) if id == bound[2] && !has_xdg_surfaces => {
                    bound[2] = 0;
                    objects &= !(1 << id);
                    event(stream, 1, 1, &[id])?;
                }
                (id, 1, 20)
                    if id == surface_id
                        && (xdg_id == 0 || shell.acked || word(bytes, 8) == 0)
                        && word(bytes, 12) == 0
                        && word(bytes, 16) == 0 =>
                {
                    log(format_args!(
                        "[WAYLAND] attach surface={id} version=1 buffer={} offset={:?} buffers={:?}\n",
                        word(bytes, 8), [12, 16].map(|at| word(bytes, at) as i32),
                        buffers.map(|slot| slot.map(|buffer| buffer.id)),
                    ));
                    log(format_args!("[WAYLAND] xdg={xdg_id} top={toplevel_id} serial={} ack={} mapped={} bounds={:?} pending_buffer={:?}\n",
                        shell.serial, shell.acked, shell.window.is_some(), shell.bounds, match shell.pending { Attachment::Attach(buffer) => Some(buffer.id), Attachment::Detach => Some(0), Attachment::Unchanged => None }));
                    log(format_args!("[WAYLAND] presented={:?} pending_geometry={:?}\n", shell.presented_geometry, shell.geometry.pending));
                    shell.pending = if word(bytes, 8) == 0 { Attachment::Detach } else { Attachment::Attach(
                        buffers
                            .iter()
                            .flatten()
                            .find(|buf| buf.id == word(bytes, 8))
                            .copied()
                            .ok_or("unknown attachment")?,
                    ) };
                }
                (id, 2, 24) if id == surface_id && (xdg_id == 0 || shell.acked) => {}
                (id, 3, 12) if id == surface_id && (xdg_id == 0 || shell.acked) && shell.callback.is_none() => {
                    shell.callback = Some(claim_object(&mut objects, word(bytes, 8))?);
                }
                (id, 6, 8) if id == surface_id && (shell.acked || shell.serial != 0) => {
                    if !shell.pending_hints.valid() { return invalid_size(stream, toplevel_id); }
                    if shell.current_hints != shell.pending_hints {
                        if shell.window.as_ref().is_some_and(|w| !w.set_size_hints(shell.pending_hints)) {
                            return Err("SGP size hints");
                        }
                        shell.current_hints = shell.pending_hints;
                    }
                    let attrs = surfaces[id as usize].as_mut().unwrap();
                    let changed = attrs.pending.input != attrs.current.input;
                    attrs.commit();
                    let buffer = match core::mem::take(&mut shell.pending) {
                        Attachment::Unchanged => None,
                        Attachment::Attach(buffer) => Some(buffer),
                        Attachment::Detach => {
                            if shell.window.is_some() || shell.close_sent {
                                seat.leave(stream, id, &mut next_serial)?;
                                *shell = ShellSurface {
                                    xdg: xdg_id,
                                    top: toplevel_id,
                                    callback: shell.callback.take(),
                                    ..Default::default()
                                };
                            }
                            log(format_args!("[WAYLAND] committed null attachment surface={id}\n"));
                            None
                        }
                    };
                    if let Some((pool_slot, (offset, stride, width, height))) =
                        buffer.and_then(|b| b.layout.map(|layout| (b.pool_slot, layout)))
                    {
                        let count = width * height;
                        shell.pixels.clear();
                        shell.pixels.try_reserve_exact(count).map_err(|_| "SHM snapshot allocation")?;
                        let pool = &pools[pool_slot].as_ref().unwrap().1;
                        for row in 0..height {
                            for column in 0..width {
                                let addr = unsafe { pool.addr.add(offset + row * stride + column * 4) };
                                let pixel = unsafe { u32::from_le_bytes(core::array::from_fn(|index| addr.add(index).read_volatile())) };
                                shell.pixels.push(pixel | 0xff000000);
                            }
                        }
                        shell.bounds = Some([width as i32, height as i32]);
                    }
                    let geometry = match shell.geometry.commit(shell.bounds) {
                        Ok(geometry) => geometry,
                        Err(()) => return invalid_geometry(stream, xdg_id),
                    };
                    let geometry_changed = shell.presented_geometry != geometry;
                    if let Some(Geometry([left, top, width, height])) = geometry {
                        if !shell.close_sent && (buffer.is_some_and(|b| b.layout.is_some()) || geometry_changed) {
                            if fixture && frame == 2 {
                                return Err("fixture frame limit");
                            }
                            let first = shell.window.is_none();
                            if first {
                                if !fixture { next_poll = 0; }
                                if !desktop::wait_for_desktop(120_000) {
                                    return Err("desktop unavailable");
                                }
                                debug_log("[WL-FIXTURE] desktop ready for first commit\n");
                                shell.window = Some(
                                    Window::connect_with_flags(
                                        WindowConfig {
                                            width: width as u32,
                                            height: height as u32,
                                            title: TITLE,
                                            decoration: WindowDecoration::Normal,
                                        },
                                        if fixture { SgpMsg::config_flags::Z_ON_TOP } else { 0 },
                                    )
                                    .ok_or("SGP window creation")?,
                                );
                            }
                            let window = shell.window.as_mut().unwrap();
                            if first && !window.set_size_hints(shell.current_hints) { return Err("SGP initial size hints"); }
                            if first && shell.title.as_deref().is_some_and(|title| !window.set_title(title)) {
                                return Err("SGP initial title");
                            }
                            if !first && shell.resize_target.is_none() && shell.presented_geometry.is_some_and(|rect| rect.0[2..] != [width, height])
                                && !window.set_client_size(width as u32, height as u32) {
                                return Err("SGP client size");
                            }
                            if !first && shell.resize_target.is_none() {
                                let _ = window.take_window_event();
                            }
                            if fixture && first && !window.set_close_grace(2000) {
                                return Err("SGP close grace");
                            }
                            let [surface_width, surface_height] = shell.bounds.unwrap();
                            let mut canvas = window.canvas();
                            let mut hash = 2166136261u32;
                            for y in 0..height {
                                for x in 0..width {
                                    let pixel = if x + left < surface_width && y + top < surface_height {
                                        shell.pixels[((y + top) * surface_width + x + left) as usize]
                                    } else {
                                        0xff000000
                                    };
                                    hash = (hash ^ pixel).wrapping_mul(16777619);
                                    canvas.put_pixel(x as i32, y as i32, Color(pixel));
                                }
                            }
                            #[cfg(feature = "pointer-fixture")]
                            { presented_surface = id; }
                            frame += 1;
                            log(format_args!("[WAYLAND] geometry committed surface={id} rect={:?}\n", [left, top, width, height]));
                            log(format_args!("[WL-FIXTURE] wl_surface.commit frame={frame} buffer={} hash={hash:08x}\n", buffer.map_or(0, |b| b.id)));
                            window.commit();
                            log(format_args!(
                                "[WL-FIXTURE] SGP commit returned frame={frame}\n"
                            ));
                        }
                        if changed || geometry_changed {
                            let translate = |region: &Region| {
                                region.0.iter().filter_map(|&[x,y,r,b]| {
                                    let rect = [x.saturating_sub(left).max(0), y.saturating_sub(top).max(0),
                                        r.saturating_sub(left).min(width), b.saturating_sub(top).min(height)];
                                    (rect[0] < rect[2] && rect[1] < rect[3]).then_some(rect)
                                }).collect::<alloc::vec::Vec<_>>()
                            };
                            let translated = attrs.current.input.as_ref().map(translate);
                            if let Some(window) = &shell.window {
                                if !window.set_input_region(translated.as_deref()) {
                                    return Err("SGP input region");
                                }
                            }
                        }
                    }
                    shell.presented_geometry = geometry;
                    if shell.serial == 0 && shell.resize_target.is_some_and(|target|
                        geometry.is_some_and(|Geometry([_, _, w, h])| target == [w as u32, h as u32]))
                    {
                        shell.resize_target = None;
                        shell.configured_size = None;
                    }
                    if let Some(buffer) = buffer {
                        if buffer.layout.is_none() {
                            log(format_args!("[WL-FIXTURE] skipped invalid buffer={}\n", buffer.id));
                        }
                        if buffer.id != 0 {
                            event(stream, buffer.id, 0, &[])?;
                            log(format_args!("[WAYLAND] release sent buffer={} frame={frame}\n", buffer.id));
                        }
                    }
                    if let Some(id) = shell.callback.take() {
                        event(stream, id, 0, &[monotonic_millis() as u32])?;
                        event(stream, 1, 1, &[id])?;
                        objects &= !(1 << id);
                    }
                }
                _ => {
                    log(format_args!("[WAYLAND] rejected object={id} opcode={opcode} bytes={}\n", msg.len));
                    return Err("unsupported request or invalid order");
                }
            }
            for (index, pool) in pools.iter_mut().enumerate() {
                if pool.as_ref().is_some_and(|(id, _)| *id == 0)
                    && !buffers.iter().flatten().any(|buffer| buffer.pool_slot == index)
                    && !shells.iter().any(|role| matches!(role.pending,
                        Attachment::Attach(buffer) if buffer.pool_slot == index))
                {
                    *pool = None;
                }
            }
        }
        if pending_right.is_some() {
            return Err("unconsumed FD at EOF");
        }
        if !fixture { Ok(()) } else if frame == 2 {
            debug_log("[WL-FIXTURE] peer EOF after frame=2\n");
            Ok(())
        } else {
            Err("EOF before two frames")
        }
    })();
    drop(pending_right);
    drop(pools);
    let live = objects.count_ones();
    let region_count = regions.iter().flatten().count();
    let surface_count = surfaces.iter().flatten().count();
    drop(regions);
    drop(surfaces);
    let windows = shells.iter().filter(|role| role.window.is_some()).count();
    drop(shells);
    if windows != 0 { debug_log("[WL-FIXTURE] SGP close returned\n"); }
    log(format_args!("[WAYLAND] client teardown objects={live} regions={region_count} surfaces={surface_count}\n"));
    result
}
