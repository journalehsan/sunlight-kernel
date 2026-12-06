//! Merge physical ownership while preserving transitions from each source.

#[derive(Default)]
pub struct Sources {
    ps2: [u64; 4],
    usb: [u8; 14],
}

fn position(code: u8) -> (usize, u64) {
    (usize::from(code / 64), 1 << (code % 64))
}

pub fn modifier(code: u8) -> bool {
    matches!(code, 0x1d | 0x2a | 0x36 | 0x38 | 0x9d | 0xb8 | 0xdb | 0xdc)
}

impl Sources {
    fn ps2_down(&self, code: u8) -> bool {
        let (word, mask) = position(code);
        self.ps2[word] & mask != 0
    }

    pub fn ps2(&mut self, code: u8, down: bool) -> bool {
        let (word, mask) = position(code);
        let already_down = self.ps2_down(code);
        if down {
            self.ps2[word] |= mask;
        } else {
            self.ps2[word] &= !mask;
        }
        // Preserve PS/2 typematic presses. A first press or final release
        // belongs to the logical key only if USB does not already hold it.
        (down && already_down) || !self.usb.contains(&code)
    }

    pub fn usb(&mut self, keys: [u8; 14], mut emit: impl FnMut(u8, bool)) {
        let previous = core::mem::replace(&mut self.usb, keys);
        // Release ordinary keys before modifiers. Press modifiers before
        // ordinary keys so a single report can express a full chord.
        for (old, new, down, mods) in [
            (&previous, &keys, false, false),
            (&previous, &keys, false, true),
            (&keys, &previous, true, true),
            (&keys, &previous, true, false),
        ] {
            for (index, &code) in old.iter().enumerate() {
                if code != 0
                    && modifier(code) == mods
                    && !old[..index].contains(&code)
                    && !new.contains(&code)
                    && !self.ps2_down(code)
                {
                    emit(code, down);
                }
            }
        }
    }

    pub fn usb_down(&self, code: u8) -> bool {
        code != 0 && self.usb.contains(&code)
    }
}

/// A detached generation cannot be reopened by a delayed snapshot.
#[derive(Default)]
pub struct Connection {
    generation: u64,
    attached: bool,
}

impl Connection {
    /// Returns whether old USB state needs to be cleared before applying this
    /// accepted snapshot. None denotes a stale or invalid generation.
    pub fn accept(&mut self, generation: u64, attached: bool) -> Option<bool> {
        if generation == 0
            || generation < self.generation
            || (generation == self.generation && !self.attached)
        {
            return None;
        }
        let clear = generation != self.generation || !attached;
        self.generation = generation;
        self.attached = attached;
        Some(clear)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

    #[test]
    fn generation_filters_late_reports_after_cleanup_and_reconnect() {
        let mut connection = Connection::default();
        assert_eq!(connection.accept(0, true), None);
        assert_eq!(connection.accept(1, true), Some(true));
        assert_eq!(connection.accept(1, true), Some(false));
        assert_eq!(connection.accept(1, false), Some(true));
        assert_eq!(connection.accept(1, true), None);
        assert_eq!(connection.accept(2, true), Some(true));
        assert_eq!(connection.accept(1, false), None);
        assert_eq!(connection.accept(2, true), Some(false));
    }

    #[test]
    fn usb_disconnect_releases_only_keys_usb_owned_exclusively() {
        let mut sources = Sources::default();
        let mut events = Vec::new();
        let mut keys = [0; 14];
        keys[..5].copy_from_slice(&[0x1e, 0x2a, 0x1e, 0x1d, 0x30]);
        assert!(sources.ps2(0x1d, true));
        sources.usb(keys, |key, down| events.push((key, down)));
        assert_eq!(events, [(0x2a, true), (0x1e, true), (0x30, true)]);
        assert!(!sources.ps2(0x2a, true));
        events.clear();
        sources.usb([0; 14], |key, down| events.push((key, down)));
        assert_eq!(events, [(0x1e, false), (0x30, false)]);
        assert!(sources.ps2(0x2a, false));
        assert!(sources.ps2(0x1d, false));
        events.clear();
        sources.usb(keys, |key, down| events.push((key, down)));
        assert_eq!(
            events,
            [(0x2a, true), (0x1d, true), (0x1e, true), (0x30, true)]
        );
    }
}
