//! Native `cat` command using the Sunlight libc userland path.

#![no_std]
#![no_main]

use sunlight_libc::{crt0, exit, write_all, MAX_ARGS, STDERR};
use sunlight_utils::cat::{self, NativeIo};

#[cfg(feature = "vfs-protected-boot-io")]
#[path = "../protected_boot_io.rs"]
mod protected_boot_io;

const MAX_ARG_LENGTH: usize = 256;

#[cfg(not(test))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    #[cfg(feature = "vfs-protected-boot-io")]
    {
        struct Serial;
        impl core::fmt::Write for Serial {
            fn write_str(&mut self, text: &str) -> core::fmt::Result {
                sunlight_ipc::debug_log(text);
                Ok(())
            }
        }
        use core::fmt::Write;
        let _ = writeln!(Serial, "[BOOT-IO] consumer failure {}", _info);
    }
    let _ = write_all(STDERR, b"cat: panic\n");
    exit(101);
}

#[no_mangle]
pub extern "C" fn _start(argc: u64, argv: *const *const u8) -> ! {
    let mut pointers = [core::ptr::null::<u8>(); MAX_ARGS + 1];
    let count = unsafe { crt0::collect_raw_args(argc, argv, &mut pointers) };
    let mut args = [&[][..]; MAX_ARGS + 1];
    for (index, slot) in args.iter_mut().enumerate().take(count) {
        let ptr = pointers[index];
        let len = unsafe { crt0::cstr_len(ptr, MAX_ARG_LENGTH) };
        *slot = unsafe { core::slice::from_raw_parts(ptr, len) };
    }

    #[cfg(feature = "vfs-protected-boot-io")]
    if let [_, b"--protected-boot-io", phase] = &args[..count] {
        protected_boot_io::run(phase);
        exit(37);
    }

    let mut io = NativeIo;
    let status = cat::run(cat::user_args(&args[..count]), &mut io);
    exit(status as u64);
}
