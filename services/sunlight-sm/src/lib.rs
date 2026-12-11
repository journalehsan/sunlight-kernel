#![no_std]

#[cfg(test)]
macro_rules! serial_println {
    ($($arg:tt)*) => { let _ = core::format_args!($($arg)*); };
}
#[cfg(test)]
pub(crate) use serial_println;
#[cfg(test)]
mod block;
