#[macro_export]
macro_rules! serial_println {
    ($($arg:tt)*) => { let _ = format_args!($($arg)*); };
}

mod timekeeping {
    pub const NS_PER_TICK: u64 = 10_000_000;
    pub const TICK_HZ: u64 = 100;
}

mod device {
    mod lapic {
        pub fn timer_frequency_hz() -> u64 {
            62_500_000
        }
    }

    mod shadow_clock {
        pub fn source() -> (&'static str, u64) {
            ("ticks", 10_000_000)
        }
    }

    mod clock_event {
        #[allow(dead_code)]
        mod selection {
            include!("../../kernel/src/arch/x86_64/clock_event/selection.rs");
        }
    }
}
