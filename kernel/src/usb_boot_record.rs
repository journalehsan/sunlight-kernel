use x86_64::instructions::port::Port;

static RECORD: spin::Once<[u64; 15]> = spin::Once::new();

pub(crate) fn word(index: usize) -> Option<u64> {
    RECORD.get()?.get(index).copied()
}

pub(crate) fn capture() {
    if option_env!("SUNLIGHT_USB_PROVISION") != Some("1") {
        return;
    }
    let mut selector = Port::<u16>::new(0x510);
    let mut data = Port::<u8>::new(0x511);
    unsafe {
        selector.write(0);
        if core::array::from_fn::<_, 4, _>(|_| data.read()) != *b"QEMU" {
            return;
        }
        selector.write(0x19);
        let count = u32::from_be_bytes(core::array::from_fn(|_| data.read()));
        if count > 1024 { return; }
        let mut found = None;
        for _ in 0..count {
            let size = u32::from_be_bytes(core::array::from_fn(|_| data.read()));
            let key = u16::from_be_bytes(core::array::from_fn(|_| data.read()));
            let _: [u8; 2] = core::array::from_fn(|_| data.read());
            let name: [u8; 56] = core::array::from_fn(|_| data.read());
            if name.split(|&byte| byte == 0).next() == Some(b"opt/sunlight/block-fixture") {
                if size != 120 || found.replace(key).is_some() { return; }
            }
        }
        if let Some(key) = found {
            selector.write(key);
            RECORD.call_once(|| core::array::from_fn(|_| {
                u64::from_le_bytes(core::array::from_fn(|_| data.read()))
            }));
        }
    }
}
