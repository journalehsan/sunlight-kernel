#![no_std]
#![no_main]

use core::fmt::{self, Write};
use sunlight_libc::{
    close, fstat, lseek, open, open_with_flags_mode, read, read_dir_from, spawn_with_stdio_env,
    stat, unlink, waitpid, write, yield_now, DirEntry, Errno, Fd, O_CREAT, O_EXCL, O_RDWR,
};

struct Case {
    name: &'static str,
    elf: &'static [u8],
    args: &'static [&'static [u8]],
    input: &'static [u8],
    environment: &'static [u8],
}
include!(env!("SUNLIGHT_NATIVE_C_CASES"));

const IMAGE: &[u8] = b"/tmp/native-c.elf";
const STREAMS: [&[u8]; 3] = [b"/tmp/native-c.stdin", b"/tmp/native-c.stdout", b"/tmp/native-c.stderr"];
const WORK: &[u8] = b"/tmp/native-c-work";

struct Record {
    bytes: [u8; 256],
    length: usize,
}

impl Write for Record {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let end = self.length + text.len();
        self.bytes.get_mut(self.length..end).ok_or(fmt::Error)?.copy_from_slice(text.as_bytes());
        self.length = end;
        Ok(())
    }
}

fn log(args: fmt::Arguments<'_>) {
    let mut record = Record { bytes: [0; 256], length: 0 };
    let _ = record.write_fmt(args);
    unsafe {
        sunlight_libc::sys::syscall2(
            sunlight_libc::sys::SYS_DEBUG_LOG, record.bytes.as_ptr() as u64, record.length as u64,
        );
    }
}

fn control(command: u64, argument: u64, output: u64) -> u64 {
    unsafe { sunlight_libc::sys::syscall3(0xf1dc, command, argument, output) }
}

fn snapshot(case: usize) -> [u64; 6] {
    let mut values = [0; 6];
    assert_eq!(control(0, case as u64, values.as_mut_ptr() as u64), 0);
    values
}

fn names() -> usize {
    let mut entries = [DirEntry::zeroed(); 8];
    let mut offset = 0;
    loop {
        let count = read_dir_from(b"/tmp", &mut entries, offset).unwrap();
        if count == 0 {
            return offset;
        }
        offset += count;
    }
}

fn create(path: &[u8], bytes: &[u8], mode: u16) -> Fd {
    let fd = open_with_flags_mode(path, O_RDWR | O_CREAT | O_EXCL, mode).unwrap();
    let mut remaining = bytes;
    while !remaining.is_empty() {
        let n = write(fd, remaining).unwrap();
        assert!(n > 0);
        remaining = &remaining[n..];
    }
    assert_eq!(lseek(fd, 0, 0), Ok(0));
    fd
}

fn capture(number: usize, stream: usize, fd: Fd) -> usize {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let size = fstat(fd).unwrap().size as usize;
    assert!(size <= 1024 * 1024, "Native C capture exceeds limit");
    assert_eq!(lseek(fd, 0, 0), Ok(0));
    let mut received = 0;
    loop {
        let mut bytes = [0; 96];
        let count = read(fd, &mut bytes).unwrap();
        if count == 0 {
            break;
        }
        let mut hex = [0; 192];
        for (pair, byte) in hex.chunks_exact_mut(2).zip(&bytes[..count]) {
            pair[0] = HEX[(byte >> 4) as usize];
            pair[1] = HEX[(byte & 15) as usize];
        }
        log(format_args!(
            "[NATIVE-C-STREAM] case={} fd={} hex={}",
            number, stream, core::str::from_utf8(&hex[..count * 2]).unwrap(),
        ));
        received += count;
    }
    assert_eq!(received, size);
    size
}

fn case_run(number: usize, case: &Case) {
    let names_before = names();
    let before = snapshot(number);
    let image = create(IMAGE, case.elf, 0o755);
    assert!(case.elf.len() <= 64 * 1024 * 1024);
    let mut copied = 0;
    let mut buffer = [0; 4096];
    while copied < case.elf.len() {
        let n = read(image, &mut buffer).unwrap();
        assert!(n > 0);
        assert_eq!(&buffer[..n], &case.elf[copied..copied + n]);
        copied += n;
    }
    assert_eq!(read(image, &mut buffer), Ok(0));
    close(image).unwrap();

    close(create(STREAMS[0], case.input, 0o600)).unwrap();
    let input = open(STREAMS[0]).unwrap();
    let output = create(STREAMS[1], &[], 0o600);
    let error = create(STREAMS[2], &[], 0o600);
    let mut argv: [&[u8]; 64] = [&[]; 64];
    argv[0] = IMAGE;
    argv[1..1 + case.args.len()].copy_from_slice(case.args);
    let pid = spawn_with_stdio_env(
        IMAGE, &argv[..1 + case.args.len()], Some(input), Some(output), Some(error), case.environment,
    ).unwrap();
    log(format_args!("[NATIVE-C-START] case={} name={} pid={} bytes={} uid=1000",
        number, case.name, pid, case.elf.len()));
    close(input).unwrap();
    unlink(IMAGE).unwrap();
    let code = waitpid(pid).unwrap() as i64;
    let out = capture(number, 1, output);
    let err = capture(number, 2, error);
    close(output).unwrap();
    close(error).unwrap();
    for path in STREAMS {
        unlink(path).unwrap();
    }
    match stat(WORK) {
        Ok(_) => unlink(WORK).unwrap(),
        Err(Errno::NoEntry) => {}
        Err(error) => panic!("Native C work file lookup: {:?}", error),
    }
    let names_after = names();
    let after = snapshot(number);
    let clean = names_before == names_after
        && before[0] == after[0]
        && before[3..5] == after[3..5]
        && (WANTS_NETWORK || (before[1..3] == after[1..3] && before[5] == after[5]));
    log(format_args!("[NATIVE-C-INET] before={} after={}", before[5], after[5]));
    log(format_args!(
        "[NATIVE-C-RESULT] case={} exit={} stdout={} stderr={} clean={} file_before={} file_after={} private_before={} private_after={} pt_before={} pt_after={} rows={}:{} refs={}:{} names={}:{}",
        number, code, out, err, u8::from(clean), before[0], after[0], before[1], after[1],
        before[2], after[2], before[3], after[3], before[4], after[4], names_before, names_after,
    ));
    assert!(clean, "Native C resource accounting mismatch");
}

fn protected_staging() {
    use sunlight_libc::sys::{check, syscall2, syscall6};
    const STAGE: &[u8] = b"/etc/sunlight/.synthetic.tmp.1\0";
    const DEST: &[u8] = b"/etc/sunlight/synthetic.fixture\0";
    const PAYLOAD: &[u8] = b"synthetic staging fixture\n";
    let create_stage = || check(unsafe { syscall2(69, STAGE.as_ptr() as u64, 0o600) })
        .map(|fd| Fd(fd as u32));
    let publish = |fd: Fd| unsafe {
        syscall6(75, STAGE.as_ptr() as u64, DEST.as_ptr() as u64, 0o600, 0, fd.0 as u64, 0)
    };
    let before = snapshot(0);
    assert!(create_stage().is_err());
    assert_eq!(publish(Fd(0)), u64::MAX);
    assert_eq!(control(3, 0, 0), 0);
    let stage = create_stage().unwrap();
    assert_eq!(fstat(stage).unwrap().mode & 0o777, 0o600);
    assert_eq!(write(stage, PAYLOAD), Ok(PAYLOAD.len()));
    assert!(read(stage, &mut [0; 1]).is_err());
    assert_eq!(publish(stage), 0);
    close(stage).unwrap();

    let rejected = create_stage().unwrap();
    assert_eq!(write(rejected, b"unpublished"), Ok(11));
    assert_eq!(publish(rejected), u64::MAX - 1);
    close(rejected).unwrap();
    close(create_stage().unwrap()).unwrap();
    close(create_stage().unwrap()).unwrap();

    let published = open(&DEST[..DEST.len() - 1]).unwrap();
    let mut bytes = [0; PAYLOAD.len()];
    assert_eq!(read(published, &mut bytes), Ok(PAYLOAD.len()));
    assert_eq!(&bytes, PAYLOAD);
    assert_eq!(read(published, &mut bytes), Ok(0));
    close(published).unwrap();
    assert_eq!(snapshot(0)[3..5], before[3..5]);
    log(format_args!("[PROTECTED-STAGING] authorization publish contents compensation settlement PASS"));
}

#[no_mangle]
extern "C" fn _start() -> ! {
    while stat(b"/tmp").is_err() {
        yield_now();
    }
    if PROTECTED_STAGING {
        protected_staging();
    }
    for (number, case) in CASES.iter().enumerate() {
        case_run(number, case);
    }
    loop {
        let code = control(1, 0, 0) as i64;
        if code != i64::MIN {
            assert_eq!(code, 0);
            break;
        }
        yield_now();
    }
    log(format_args!("[NATIVE-C-DONE] cases={}", CASES.len()));
    control(2, 0, 0);
    sunlight_libc::exit(0);
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    log(format_args!("[NATIVE-C-RUNNER-FAIL] {}", info));
    control(2, 1, 0);
    sunlight_libc::exit(101);
}
