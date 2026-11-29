use sunlight_ipc::debug_log;
use sunlight_libc::{
    close, fstat, lseek, open, open_with_flags, read, read_dir, stat, write, DirEntry, Errno,
    FT_FILE, O_RDWR, O_WRONLY,
};

const DIRECTORY: &[u8] = b"/boot/PROBE";
const ABSENT: &[u8] = b"/boot/PROBE/MISSING.TXT";
const INPUT: &[u8] = b"/boot/PROBE/DATA.TXT";
const PAYLOAD: &[u8] = b"Sunlight protected boot ordinary file payload\n";
const BOOT_WRITE: &[u8] = b"/boot/PROBE/WRITE.TXT";
const BOOT_SEED: &[u8] = b"BOOT-OLD--------";
const DESCRIPTOR_CHECKPOINT: u64 = 0xf1d0;
const OTHER: &[u8] = b"/mnt/OTHER.TXT";
const OTHER_UPDATE: &[u8] = b"nonboot-payload\n";

fn verify(path: &[u8], payload: &[u8]) {
    assert_eq!(stat(path).expect("path stat").size, payload.len() as u64);
    let fd = open(path).expect("ordinary open");
    assert_eq!(
        unsafe { sunlight_libc::sys::syscall2(DESCRIPTOR_CHECKPOINT, fd.0 as u64, 1) },
        1
    );
    assert_eq!(
        fstat(fd).expect("description stat").size,
        payload.len() as u64
    );
    let mut bytes = [0; 128];
    let mut offset = 0;
    while offset < payload.len() {
        let count = read(fd, &mut bytes[offset..payload.len()]).expect("ordinary read");
        assert_ne!(count, 0);
        offset += count;
    }
    assert_eq!(&bytes[..offset], payload);
    assert_eq!(read(fd, &mut bytes[..1]), Ok(0));
    assert_eq!(lseek(fd, 2, 0), Ok(2));
    let alias = sunlight_libc::dup(fd).expect("duplicate service descriptor");
    assert_eq!(read(alias, &mut bytes[..4]), Ok(4));
    assert_eq!(&bytes[..4], &payload[2..6]);
    assert_eq!(lseek(fd, 0, sunlight_libc::SEEK_CUR), Ok(6));
    close(alias).expect("release duplicate");
    close(fd).expect("ordinary close");
    assert_eq!(
        unsafe { sunlight_libc::sys::syscall2(DESCRIPTOR_CHECKPOINT, fd.0 as u64, 0) },
        1
    );
    // CLOSE consumes the fd immediately. A later copied file request keeps
    // the caller alive through the service's ordered CLOSE acknowledgement.
    assert_eq!(open(ABSENT), Err(Errno::NoEntry));
}

fn replace(path: &[u8], payload: &[u8]) {
    let fd = open_with_flags(path, O_RDWR).expect("authorized open");
    assert_eq!(fstat(fd).expect("fixture size").size, payload.len() as u64);
    assert_eq!(write(fd, payload), Ok(payload.len()));
    sunlight_libc::file_sync(fd).expect("ordinary persistent file sync");
    debug_log("[VFS-C2K2B1] native persistent file sync returned success");
    close(fd).expect("close writer");
    verify(path, payload);
}

pub fn run(phase: &[u8]) {
    match phase {
        b"stdio-child" => {
            let mut input = [0; 4];
            assert_eq!(read(sunlight_libc::Fd(0), &mut input), Ok(4));
            assert_eq!(&input, b"unli");
            assert_eq!(write(sunlight_libc::Fd(1), b"out"), Ok(3));
            assert_eq!(write(sunlight_libc::Fd(2), b"err"), Ok(3));
        }
        b"stdio-pipe-child" => {
            assert_eq!(unsafe { sunlight_libc::sys::syscall2(DESCRIPTOR_CHECKPOINT, 0, 7) }, 1);
            let mut input = [0; 1];
            assert_eq!(read(sunlight_libc::Fd(0), &mut input), Ok(1));
            assert_eq!(&input, b"!");
            use sunlight_libc::sys::{syscall4, SYS_SOCKETPAIR};
            const AF_UNIX: u64 = 1;
            const SOCK_STREAM: u64 = 1;
            let mut sockets = [u32::MAX; 2];
            assert_eq!(unsafe {
                syscall4(SYS_SOCKETPAIR, AF_UNIX, SOCK_STREAM, 0, sockets.as_mut_ptr() as u64)
            }, 0);
            let [sender, receiver] = sockets.map(sunlight_libc::Fd);
            assert_eq!(write(sender, b"S"), Ok(1));
            assert_eq!(read(receiver, &mut input), Ok(1));
            assert_eq!(&input, b"S");
            close(sender).unwrap();
            close(receiver).unwrap();
            debug_log("[VFS-C2K1] mixed file, TTY, pipe and socket I/O PASS");
            assert_eq!(write(sunlight_libc::Fd(1), b"pipe-gated"), Ok(10));
            assert_eq!(write(sunlight_libc::Fd(2), b"tty\n"), Ok(4));
        }
        b"stdio" => {
            use sunlight_libc::{spawn_with_stdio, unlink, waitpid, O_CLOEXEC, O_CREAT, O_EXCL};
            for linux in [false, true] {
                let output_path = b"/tmp/c2k1-stdio";
                let input = open(INPUT).unwrap();
                assert_eq!(lseek(input, 1, sunlight_libc::SEEK_SET), Ok(1));
                let output = sunlight_libc::open_with_flags_mode(
                    output_path, O_RDWR | O_CREAT | O_EXCL | O_CLOEXEC, 0o600,
                ).unwrap();
                let (path, args): (&[u8], &[&[u8]]) = if linux {
                    (b"/bin/helios-boot-io", &[b"helios-boot-io", b"stdio"])
                } else {
                    (b"/bin/cat", &[b"cat", b"--protected-boot-io", b"stdio-child"])
                };
                if !linux {
                    assert_eq!(unsafe { sunlight_libc::sys::syscall2(DESCRIPTOR_CHECKPOINT, 0, 4) }, 1);
                    assert!(spawn_with_stdio(path, args, Some(input), Some(output), Some(output)).is_err());
                    assert_eq!(lseek(input, 0, sunlight_libc::SEEK_CUR), Ok(1));
                    assert_eq!(lseek(output, 0, sunlight_libc::SEEK_CUR), Ok(0));
                }
                let child = spawn_with_stdio(path, args, Some(input), Some(output), Some(output))
                    .expect("ordinary stdio redirection");
                close(input).unwrap();
                assert_eq!(waitpid(child), Ok(37));
                assert_eq!(lseek(output, 0, sunlight_libc::SEEK_CUR), Ok(6));
                assert_eq!(lseek(output, 0, sunlight_libc::SEEK_SET), Ok(0));
                let mut result = [0; 7];
                assert_eq!(read(output, &mut result), Ok(6));
                assert_eq!(&result[..6], b"outerr");
                close(output).unwrap();
                unlink(output_path).unwrap();
                debug_log(if linux {
                    "[VFS-C2K1] Helios inherited stdio payload and offset PASS"
                } else {
                    "[VFS-C2K1] native inherited stdio payload and offset PASS"
                });
            }
            assert_eq!(unsafe { sunlight_libc::sys::syscall2(DESCRIPTOR_CHECKPOINT, 0, 6) }, 1);
            let output_path = b"/tmp/c2k1-pipe";
            let output = sunlight_libc::open_with_flags_mode(
                output_path, O_RDWR | O_CREAT | O_EXCL, 0o600,
            ).unwrap();
            let (read_end, write_end) = sunlight_libc::pipe().unwrap();
            let child = spawn_with_stdio(
                b"/bin/cat", &[b"cat", b"--protected-boot-io", b"stdio-pipe-child"],
                Some(read_end), Some(output), None,
            ).unwrap();
            close(output).unwrap();
            close(read_end).unwrap();
            assert_eq!(write(write_end, b"!"), Ok(1));
            close(write_end).unwrap();
            assert_eq!(waitpid(child), Ok(37));
            let result = open(output_path).unwrap();
            let mut bytes = [0; 11];
            assert_eq!(read(result, &mut bytes), Ok(10));
            assert_eq!(&bytes[..10], b"pipe-gated");
            close(result).unwrap();
            unlink(output_path).unwrap();
            debug_log("[VFS-C2K1] pipe-gated child wrote after parent closure PASS");
        }
        b"denial" => {
            debug_log("[BOOT-IO] ordinary authenticated consumer entered");
            use sunlight_libc::{chdir, mkdir, open_with_flags_mode, rename, unlink, O_CREAT, O_EXCL};
            let directory = b"/tmp/c2k-namespace";
            mkdir(directory, 0o700).expect("ordinary mkdir");
            assert_eq!(stat(directory).expect("ordinary stat after mkdir").file_type, sunlight_libc::FT_DIR);
            chdir(directory).expect("ordinary chdir after mkdir");
            let fd = open_with_flags_mode(b"created", O_RDWR | O_CREAT | O_EXCL, 0o600)
                .expect("ordinary relative create after chdir");
            assert_eq!(
                unsafe { sunlight_libc::sys::syscall2(DESCRIPTOR_CHECKPOINT, fd.0 as u64, 1) },
                1
            );
            assert_eq!(write(fd, b"cwd"), Ok(3));
            close(fd).expect("close relative file");
            rename(b"created", b"renamed").expect("ordinary relative rename");
            let fd = open(b"renamed").expect("ordinary relative reopen");
            let mut bytes = [0; 3];
            assert_eq!(read(fd, &mut bytes), Ok(3));
            assert_eq!(&bytes, b"cwd");
            close(fd).expect("close reopened file");
            unlink(b"renamed").expect("ordinary relative unlink");
            assert_eq!(stat(b"renamed").err(), Some(Errno::NoEntry));
            chdir(b"/").expect("return to service root");
            debug_log("[BOOT-IO] mkdir stat chdir relative file lifecycle PASS");
            verify(b"/boot/HELLO.TXT", b"SunlightOS FAT32 boot volume\n");
            verify(b"/boot/BOOT/PHASE35.TXT", b"Phase 3.5 FAT32 OK\n");
            assert_eq!(open(b"/boot/MISSING.TXT"), Err(Errno::NoEntry));
            debug_log("[SunlightOS] Phase 3.5 OK");
            let mut entries = [DirEntry::zeroed(); 8];
            let count = read_dir(DIRECTORY, &mut entries).expect("boot enumeration");
            assert!(entries[..count]
                .iter()
                .any(|entry| { entry.name_bytes() == b"DATA.TXT" && entry.file_type == FT_FILE }));
            verify(INPUT, PAYLOAD);
            assert_eq!(open_with_flags(BOOT_WRITE, O_WRONLY), Err(Errno::Access));
            debug_log("[BOOT-IO] enumerate stat open read seek close and write denial PASS");
        }
        b"helios" => {
            let pid = sunlight_libc::spawn(b"/bin/helios-boot-io", &[b"helios-boot-io"], None)
                .expect("ordinary Helios spawn");
            assert_eq!(sunlight_libc::waitpid(pid), Ok(37));
        }
        b"coexist" => {
            replace(OTHER, OTHER_UPDATE);
            verify(INPUT, PAYLOAD);
            verify(BOOT_WRITE, BOOT_SEED);
            assert_eq!(stat(b"/boot/PROBE/OTHER.TXT").err(), Some(Errno::NoEntry));
            assert_eq!(stat(b"/mnt/PROBE/DATA.TXT").err(), Some(Errno::NoEntry));
            debug_log("[BOOT-IO] independent nonboot file and mount isolation PASS");
        }
        b"withdrawn" => {
            assert_eq!(stat(OTHER).err(), Some(Errno::NoEntry));
            verify(INPUT, PAYLOAD);
            verify(BOOT_WRITE, BOOT_SEED);
            debug_log("[BOOT-IO] boot readback after nonboot withdrawal PASS");
        }
        b"unpublished" => {
            assert!(open(INPUT).is_err());
            debug_log("[BOOT-FAILURE] ordinary boot open rejected");
        }
        b"busy-shutdown" => {
            let held = open(INPUT).expect("hold service description");
            assert_eq!(
                unsafe { sunlight_libc::sys::syscall2(DESCRIPTOR_CHECKPOINT, held.0 as u64, 1) },
                1
            );
            assert_eq!(unsafe { sunlight_libc::sys::syscall1(80, 0) } as i64, -9);
            assert!(open(INPUT).is_err());
            close(held).expect("drain service description after refusal");
            debug_log("[BOOT-IO] busy shutdown rejected; description closed");
        }
        b"service-loss" => {
            let files = [INPUT, OTHER].map(|path| open(path).expect("live service description"));
            for fd in files {
                assert_eq!(unsafe {
                    sunlight_libc::sys::syscall2(DESCRIPTOR_CHECKPOINT, fd.0 as u64, 1)
                }, 1);
            }
            let (child_read, parent_write) = sunlight_libc::pipe().unwrap();
            let (parent_read, child_write) = sunlight_libc::pipe().unwrap();
            let child = sunlight_libc::spawn_with_stdio(
                b"/bin/helios-boot-io",
                &[b"helios-boot-io", b"loss"],
                Some(child_read),
                Some(child_write),
                None,
            ).expect("Helios service-loss probe");
            close(child_read).unwrap();
            close(child_write).unwrap();
            let mut ready = [0];
            assert_eq!(read(parent_read, &mut ready), Ok(1));
            assert_eq!(&ready, b"R");
            close(parent_read).unwrap();
            assert_eq!(
                unsafe { sunlight_libc::sys::syscall3(DESCRIPTOR_CHECKPOINT, 3, 8, 4) },
                1
            );
            debug_log("[BOOT-LOSS] retiring VFS with two Native descriptions and one duplicated Helios description");
            sunlight_libc::kill(3, 9).expect("retire fixture VFS process");
            assert!(stat(INPUT).is_err());
            assert!(read_dir(DIRECTORY, &mut [DirEntry::zeroed()]).is_err());
            assert!(sunlight_libc::mkdir(b"/tmp/c2k6a-unavailable", 0o700).is_err());
            assert!(sunlight_libc::rename(INPUT, ABSENT).is_err());
            assert!(sunlight_libc::unlink(INPUT).is_err());
            debug_log("[BOOT-LOSS] pathname operations rejected");
            for (fd, path) in files.into_iter().zip([INPUT, OTHER]) {
                assert!(read(fd, &mut [0; 1]).is_err());
                assert!(open(path).is_err());
                debug_log("[BOOT-LOSS] stale read and new open rejected");
                close(fd).expect("drop retired description");
            }
            debug_log("[BOOT-LOSS] descriptions closed");
            assert_eq!(write(parent_write, b"G"), Ok(1));
            close(parent_write).unwrap();
            assert_eq!(sunlight_libc::waitpid(child), Ok(37));
            debug_log("[BOOT-LOSS] Helios stale I/O and pathname rejection, duplicate close and exit PASS");
        }
        _ => panic!("unknown protected boot fixture phase"),
    }
}
