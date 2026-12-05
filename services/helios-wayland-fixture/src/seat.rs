use super::{event, serial, Descriptor, Geometry};
use sunlight_ipc::{monotonic_millis, sgp::SgpMsg, SunlightSyscall};
use sunlight_libc::{mman, sys};

const KEYMAP: &[u8] = concat!(include_str!("us-keymap.xkb"), "\0").as_bytes();

pub(super) fn send_keymap(stream: &Descriptor, keyboard: u32) -> Result<(), &'static str> {
    let len = KEYMAP.len();
    let fd = unsafe {
        sys::syscall2(
            SunlightSyscall::NativeMemfdCreate as u64,
            c"wayland-keymap".as_ptr() as u64,
            1,
        )
    } as i64;
    if fd < 0 {
        return Err("keymap fd");
    }
    let fd = Descriptor(fd as i32);
    let resized = unsafe {
        sys::syscall2(
            SunlightSyscall::NativeMemfdResize as u64,
            fd.0 as u64,
            len as u64,
        )
    };
    if resized != 0 {
        return Err("keymap resize");
    }
    // The general native libc mapper accepts private mappings only. Use
    // the same native shared-descriptor ABI as wl_shm pool mapping.
    let address = unsafe {
        sys::syscall6(
            sys::SYS_MMAP,
            0,
            len as u64,
            (mman::PROT_READ | mman::PROT_WRITE) as u64,
            mman::MAP_SHARED as u64,
            fd.0 as u64,
            0,
        )
    };
    if (address as i64) <= 0 {
        return Err("keymap map");
    }
    let mapping = address as *mut u8;
    unsafe { core::ptr::copy_nonoverlapping(KEYMAP.as_ptr(), mapping, len) };
    mman::munmap(mapping, len).map_err(|_| "keymap unmap")?;

    // A Wayland fd argument has no inline wire bytes.
    let mut payload = [0; 16];
    for (bytes, word) in payload
        .chunks_exact_mut(4)
        .zip([keyboard, 16 << 16, 1, len as u32])
    {
        bytes.copy_from_slice(&word.to_le_bytes());
    }
    let mut wait = [sunlight_libc::PollFd {
        fd: stream.0,
        events: 4,
        revents: 0,
    }];
    let deadline = monotonic_millis().saturating_add(1000);
    loop {
        let sent = unsafe {
            sys::syscall4(
                SunlightSyscall::NativeUnixSendFd as u64,
                stream.0 as u64,
                fd.0 as u64,
                payload.as_ptr() as u64,
                payload.len() as u64,
            )
        } as i64;
        if sent > 0 && sent <= payload.len() as i64 {
            return super::write_event_bytes(stream, &payload[sent as usize..]);
        }
        let remaining = deadline.saturating_sub(monotonic_millis());
        if sent != -11 || remaining == 0 {
            return Err("keymap send");
        }
        sunlight_libc::poll(&mut wait, remaining as i32).map_err(|_| "keymap poll")?;
    }
}

fn evdev(code: u8, extended: bool) -> Option<u32> {
    Some(match (extended, code) {
        (false, 1..=83 | 86..=88) => u32::from(code),
        (true, 0x1c) => 96,
        (true, 0x1d) => 97,
        (true, 0x35) => 98,
        (true, 0x37) => 99,
        (true, 0x38) => 100,
        (true, 0x47) => 102,
        (true, 0x48) => 103,
        (true, 0x49) => 104,
        (true, 0x4b) => 105,
        (true, 0x4d) => 106,
        (true, 0x4f) => 107,
        (true, 0x50) => 108,
        (true, 0x51) => 109,
        (true, 0x52) => 110,
        (true, 0x53) => 111,
        (true, 0x5b) => 125,
        (true, 0x5c) => 126,
        (true, 0x5d) => 127,
        _ => return None,
    })
}

#[derive(Default)]
pub(super) struct Seat {
    pub(super) pointer: u32,
    pub(super) keyboard: u32,
    pointer_surface: u32,
    keyboard_surface: u32,
    position: [u32; 2],
    buttons: u8,
    keys: u128,
    modifiers: u32,
}

impl Seat {
    pub(super) fn leave(
        &mut self,
        stream: &Descriptor,
        surface: u32,
        next: &mut u32,
    ) -> Result<(), &'static str> {
        if self.keyboard_surface == surface {
            event(stream, self.keyboard, 2, &[serial(next), surface])?;
            self.keyboard_surface = 0;
            self.keys = 0;
            self.modifiers = 0;
        }
        if self.pointer_surface == surface {
            event(stream, self.pointer, 1, &[serial(next), surface])?;
            self.pointer_surface = 0;
            self.buttons = 0;
        }
        Ok(())
    }

    pub(super) fn snapshot(
        &mut self,
        stream: &Descriptor,
        surface: u32,
        geometry: Geometry,
        words: [u64; 8],
        next: &mut u32,
    ) -> Result<(), &'static str> {
        let flags = words[3];
        let time = monotonic_millis() as u32;
        if self.keyboard != 0 {
            let focused = flags & SgpMsg::EVENT_FLAG_FOCUSED != 0;
            if self.keyboard_surface != 0 && self.keyboard_surface != surface && focused
                || self.keyboard_surface == surface && !focused
            {
                event(
                    stream,
                    self.keyboard,
                    2,
                    &[serial(next), self.keyboard_surface],
                )?;
                self.keyboard_surface = 0;
                self.keys = 0;
                self.modifiers = 0;
            }
            if focused {
                let key = words[2];
                let (code, down, shift, ctrl, alt, meta, _) = sunlight_ipc::unpack_key_event(key);
                let modifiers = u32::from(shift)
                    | (u32::from(ctrl) << 2)
                    | (u32::from(alt) << 3)
                    | (u32::from(meta) << 6);
                if self.keyboard_surface == 0 {
                    self.keyboard_surface = surface;
                    let mut args = [0; 131];
                    args[0] = serial(next);
                    args[1] = surface;
                    let mut used = 3;
                    for slot in 0..256 {
                        if words[4 + slot / 64] & (1 << (slot % 64)) != 0 {
                            if let Some(code) = evdev((slot & 0x7f) as u8, slot >= 128) {
                                self.keys |= 1u128 << code;
                                args[used] = code;
                                used += 1;
                            }
                        }
                    }
                    args[2] = ((used - 3) * 4) as u32;
                    event(stream, self.keyboard, 1, &args[..used])?;
                    let held = |left: u32, right: u32| {
                        u32::from(self.keys & ((1u128 << left) | (1u128 << right)) != 0u128)
                    };
                    self.modifiers = held(42, 54)
                        | (held(29, 97) << 2)
                        | (held(56, 100) << 3)
                        | (held(125, 126) << 6);
                    event(
                        stream,
                        self.keyboard,
                        4,
                        &[serial(next), self.modifiers, 0, 0, 0],
                    )?;
                }
                if key != 0 && !sunlight_ipc::is_text_commit(key) {
                    if let Some(code) = evdev(code, key & sunlight_ipc::KEY_EXTENDED != 0) {
                        let bit = 1u128 << code;
                        if down != (self.keys & bit != 0) {
                            self.keys ^= bit;
                            event(
                                stream,
                                self.keyboard,
                                3,
                                &[serial(next), time, code, u32::from(down)],
                            )?;
                        }
                    }
                    if self.modifiers != modifiers {
                        self.modifiers = modifiers;
                        event(
                            stream,
                            self.keyboard,
                            4,
                            &[serial(next), modifiers, 0, 0, 0],
                        )?;
                    }
                }
            }
        }

        if self.pointer != 0 {
            let owned = flags & SgpMsg::EVENT_FLAG_POINTER_OWNED != 0;
            if self.pointer_surface != 0 && self.pointer_surface != surface && owned
                || self.pointer_surface == surface && !owned
            {
                event(
                    stream,
                    self.pointer,
                    1,
                    &[serial(next), self.pointer_surface],
                )?;
                self.pointer_surface = 0;
                self.buttons = 0;
            }
            if owned {
                let [left, top, _, _] = geometry.0;
                let x = (words[0] & 0xffff) as i32 - words[1] as i32 + left;
                let y = ((words[0] >> 16) & 0xffff) as i32 - (words[1] >> 32) as i32 + top;
                let position = [(x * 256) as u32, (y * 256) as u32];
                if self.pointer_surface == 0 {
                    self.pointer_surface = surface;
                    event(
                        stream,
                        self.pointer,
                        0,
                        &[serial(next), surface, position[0], position[1]],
                    )?;
                } else if position != self.position {
                    event(stream, self.pointer, 2, &[time, position[0], position[1]])?;
                }
                self.position = position;
                let buttons = flags as u8;
                for (index, button) in [0x110, 0x111, 0x112].into_iter().enumerate() {
                    let bit = 1 << index;
                    if (buttons ^ self.buttons) & bit != 0 {
                        event(
                            stream,
                            self.pointer,
                            3,
                            &[serial(next), time, button, u32::from(buttons & bit != 0)],
                        )?;
                    }
                }
                self.buttons = buttons;
                if flags & SgpMsg::EVENT_FLAG_WHEEL_VALID != 0 {
                    let delta = (words[0] >> SgpMsg::EVENT_WHEEL_DELTA_SHIFT) as i16;
                    event(
                        stream,
                        self.pointer,
                        4,
                        &[time, 0, (-i32::from(delta) * 256 / 12) as u32],
                    )?;
                }
            }
        }
        Ok(())
    }
}
