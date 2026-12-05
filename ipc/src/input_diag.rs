//! Fixed-size formatting and rate limiting for opt-in input tracing.

pub struct Line {
    bytes: [u8; 256],
    len: usize,
}

impl Line {
    pub const fn new() -> Self {
        Self {
            bytes: [0; 256],
            len: 0,
        }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

impl core::fmt::Write for Line {
    fn write_str(&mut self, value: &str) -> core::fmt::Result {
        let end = self.len + value.len();
        self.bytes
            .get_mut(self.len..end)
            .ok_or(core::fmt::Error)?
            .copy_from_slice(value.as_bytes());
        self.len = end;
        Ok(())
    }
}

#[derive(Default)]
pub struct Budget {
    second: u64,
    count: u16,
    total: u16,
}

impl Budget {
    pub const fn new() -> Self {
        Self {
            second: 0,
            count: 0,
            total: 0,
        }
    }

    pub fn allow(&mut self, millis: u64, per_second: u16) -> bool {
        if self.second != millis / 1000 {
            self.second = millis / 1000;
            self.count = 0;
        }
        if self.count >= per_second || self.total >= 8192 {
            return false;
        }
        self.count += 1;
        self.total += 1;
        true
    }
}
