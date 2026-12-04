#![no_std]
#![no_main]

mod extra;

/// 3000 bytes exceeds the service text bound (2048) while the encoded request
/// still fits one SHM page, so the payload bound is what rejects it.
const BIG: [u8; 3000] = [b'a'; 3000];

#[no_mangle]
pub extern "C" fn _start() -> ! {
    let text = core::str::from_utf8(&BIG).unwrap_or("");
    extra::publish("big", text, true)
}
