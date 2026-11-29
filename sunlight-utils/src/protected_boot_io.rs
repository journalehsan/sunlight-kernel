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
    assert_eq!(read(fd, &mut bytes[..4]), Ok(4));
    assert_eq!(&bytes[..4], &payload[2..6]);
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
    close(fd).expect("close writer");
    verify(path, payload);
}

pub fn run(phase: &[u8]) {
    match phase {
        b"denial" => {
            debug_log("[BOOT-IO] ordinary authenticated consumer entered");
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
        b"service-loss" => {
            let files = [INPUT, OTHER].map(|path| open(path).expect("live service description"));
            for fd in files {
                assert_eq!(unsafe {
                    sunlight_libc::sys::syscall2(DESCRIPTOR_CHECKPOINT, fd.0 as u64, 1)
                }, 1);
            }
            debug_log("[BOOT-LOSS] retiring VFS with two live descriptions");
            sunlight_libc::kill(3, 9).expect("retire fixture VFS process");
            for (fd, path) in files.into_iter().zip([INPUT, OTHER]) {
                assert!(read(fd, &mut [0; 1]).is_err());
                assert!(open(path).is_err());
                debug_log("[BOOT-LOSS] stale read and new open rejected");
                close(fd).expect("drop retired description");
            }
            debug_log("[BOOT-LOSS] descriptions closed");
        }
        _ => panic!("unknown protected boot fixture phase"),
    }
}
