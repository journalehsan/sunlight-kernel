use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{env, ffi::CString, fs::File, hint::black_box, io, os::fd::RawFd};

type Result<T> = std::result::Result<T, Failure>;

#[derive(Debug)]
struct Failure {
    operation: &'static str,
    error: io::Error,
}

fn failure(operation: &'static str) -> Failure {
    Failure {
        operation,
        error: io::Error::last_os_error(),
    }
}

fn invalid(operation: &'static str, message: &'static str) -> Failure {
    Failure {
        operation,
        error: io::Error::other(message),
    }
}

fn checked(value: libc::c_long, operation: &'static str) -> Result<libc::c_long> {
    if value < 0 {
        Err(failure(operation))
    } else {
        Ok(value)
    }
}

fn now() -> Result<u64> {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    checked(
        unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) }.into(),
        "clock_gettime(CLOCK_MONOTONIC)",
    )?;
    if time.tv_sec < 0 || !(0..1_000_000_000).contains(&time.tv_nsec) {
        return Err(invalid("clock_gettime", "invalid timespec"));
    }
    (time.tv_sec as u64)
        .checked_mul(1_000_000_000)
        .and_then(|secs| secs.checked_add(time.tv_nsec as u64))
        .ok_or_else(|| invalid("clock_gettime", "timespec overflow"))
}

fn elapsed(start: u64, end: u64) -> Result<u64> {
    end.checked_sub(start)
        .ok_or_else(|| invalid("CLOCK_MONOTONIC", "clock moved backwards"))
}

// Observe consecutive clock changes so the check also works with a quantized guest clock.
fn clock_step() -> Result<u64> {
    let mut smallest = u64::MAX;
    let mut last = now()?;
    for _ in 0..16 {
        loop {
            let current = now()?;
            let delta = elapsed(last, current)?;
            if delta > 0 {
                smallest = smallest.min(delta);
                last = current;
                break;
            }
        }
    }
    Ok(smallest)
}

const SEED: u64 = 0x1245_6789_abcd_ef01;
const MULTIPLIER: u64 = 6364136223846793005;
const INCREMENT: u64 = 1442695040888963407;

// Exponentiate the affine recurrence to check the loop using a different algorithm.
fn expected_cpu(mut count: u64) -> u64 {
    let (mut m, mut a, mut value) = (MULTIPLIER, INCREMENT, SEED);
    while count != 0 {
        if count & 1 != 0 {
            value = value.wrapping_mul(m).wrapping_add(a);
        }
        a = a.wrapping_mul(m.wrapping_add(1));
        m = m.wrapping_mul(m);
        count >>= 1;
    }
    value
}

fn close(fd: RawFd) -> Result<()> {
    checked(unsafe { libc::close(fd) }.into(), "close")?;
    Ok(())
}

struct Pipe([RawFd; 2]);

impl Pipe {
    fn new() -> Result<Self> {
        let mut ends = [-1; 2];
        checked(unsafe { libc::pipe(ends.as_mut_ptr()) }.into(), "pipe")?;
        Ok(Self(ends))
    }

    fn close_end(&mut self, end: usize) -> Result<()> {
        close(std::mem::replace(&mut self.0[end], -1))
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        for fd in self.0 {
            if fd >= 0 {
                // Normal protocol closes the parent write end explicitly before waiting.
                unsafe { libc::close(fd) };
            }
        }
    }
}

fn send(fd: RawFd, byte: u8) -> Result<()> {
    let n = unsafe { libc::write(fd, (&byte as *const u8).cast(), 1) };
    checked(n as libc::c_long, "pipe write")?;
    if n != 1 {
        return Err(invalid("pipe write", "short write"));
    }
    Ok(())
}

fn receive(fd: RawFd) -> Result<Option<u8>> {
    let mut byte = 0u8;
    let n = unsafe { libc::read(fd, (&mut byte as *mut u8).cast(), 1) };
    checked(n as libc::c_long, "pipe read")?;
    Ok((n == 1).then_some(byte))
}

fn exchange(tx: RawFd, rx: RawFd, byte: u8) -> Result<()> {
    send(tx, byte)?;
    if receive(rx)? != Some(byte) {
        return Err(invalid("pipe round trip", "unexpected byte or EOF"));
    }
    Ok(())
}

fn child(request: &mut Pipe, reply: &mut Pipe) -> Result<()> {
    request.close_end(1)?;
    reply.close_end(0)?;
    while let Some(byte) = receive(request.0[0])? {
        send(reply.0[1], byte)?;
    }
    request.close_end(0)?;
    reply.close_end(1)
}

struct Config {
    warmups: usize,
    samples: usize,
    step: u64,
}

fn quantile(sorted: &[f64], p: f64) -> f64 {
    let index = p * (sorted.len() - 1) as f64;
    let lower = index.floor() as usize;
    let upper = index.ceil() as usize;
    sorted[lower] + (index - lower as f64) * (sorted[upper] - sorted[lower])
}

fn measure(
    config: &Config,
    mut batch: impl FnMut() -> Result<()>,
    mut verify: impl FnMut() -> Result<()>,
    raw: &mut Vec<u64>,
) -> Result<()> {
    for _ in 0..config.warmups {
        batch()?;
        verify()?;
    }
    for _ in 0..config.samples {
        let start = now()?;
        batch()?;
        let duration = elapsed(start, now()?)?;
        verify()?;
        raw.push(duration);
        if duration < 1_000_000.max(config.step.saturating_mul(100)) {
            return Err(invalid(
                "batch duration",
                "too short for clock resolution; increase batch size in both guests",
            ));
        }
    }
    Ok(())
}

fn ipc(config: &Config, ops: u64, raw: &mut Vec<u64>) -> Result<()> {
    let mut request = Pipe::new()?;
    let mut reply = Pipe::new()?;
    let pid = unsafe { libc::fork() };
    checked(pid.into(), "fork")?;
    if pid == 0 {
        let code = match child(&mut request, &mut reply) {
            Ok(()) => 0,
            Err(error) if error.error.raw_os_error() == Some(libc::ENOSYS) => 2,
            Err(_) => 1,
        };
        unsafe { libc::_exit(code) }
    }

    let result = (|| {
        request.close_end(0)?;
        reply.close_end(1)?;
        exchange(request.0[1], reply.0[0], 0xa5)?;
        measure(
            config,
            || {
                for _ in 0..ops {
                    exchange(request.0[1], reply.0[0], 0x5a)?;
                }
                Ok(())
            },
            || Ok(()),
            raw,
        )
    })();
    let finish = request.close_end(1);
    let mut status = 0;
    loop {
        match checked(
            unsafe { libc::waitpid(pid, &mut status, 0) }.into(),
            "waitpid",
        ) {
            Err(error) if error.error.raw_os_error() == Some(libc::EINTR) => continue,
            Err(error) => return result.and(Err(error)),
            Ok(_) => break,
        }
    }
    if libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 2 {
        return Err(Failure {
            operation: "IPC child",
            error: io::Error::from_raw_os_error(libc::ENOSYS),
        });
    }
    result.and(finish).and(reply.close_end(0))?;
    if status != 0 {
        return Err(invalid(
            "IPC child",
            "child failed during pipe I/O or cleanup",
        ));
    }
    Ok(())
}

fn workload(ops: u64, run: impl FnOnce(&mut Vec<u64>) -> Result<()>) -> Value {
    let mut raw = Vec::new();
    let result = run(&mut raw);
    let mut report = json!({"ops_per_batch": ops, "samples_ns": raw});
    match result {
        Ok(()) => {
            let mut sorted: Vec<_> = raw.iter().map(|&ns| ns as f64 / ops as f64).collect();
            sorted.sort_by(f64::total_cmp);
            report["status"] = json!("ok");
            report["median_ns_op"] = json!(quantile(&sorted, 0.5));
            report["iqr_ns_op"] = json!(quantile(&sorted, 0.75) - quantile(&sorted, 0.25));
        }
        Err(Failure { operation, error }) => {
            let errno = error.raw_os_error();
            report["status"] = json!(if matches!(errno, Some(libc::ENOSYS | libc::EOPNOTSUPP)) {
                "unsupported"
            } else {
                "failed"
            });
            report["error"] =
                json!({"operation": operation, "message": error.to_string(), "errno": errno});
        }
    }
    report
}

fn run() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();
    if args.len() != 9 && args.len() != 10 {
        return Err("usage: compatbench FILE FILESYSTEM WARMUPS SAMPLES CPU_OPS SYSCALL_OPS FILESYSTEM_OPS IPC_OPS [REPORT]".into());
    }
    let input = CString::new(args[1].as_str())?;
    let warmups = args[3].parse()?;
    let samples = args[4].parse()?;
    let ops: Vec<u64> = args[5..9]
        .iter()
        .map(|text| text.parse())
        .collect::<std::result::Result<_, _>>()?;
    if warmups == 0 || samples < 3 || ops.contains(&0) {
        return Err("require at least one warmup, three samples and positive batch sizes".into());
    }
    // Use the absolute invocation path supplied by the VM runner. No /proc/self/exe.
    let mut digest = Sha256::new();
    io::copy(&mut File::open(&args[0])?, &mut digest)?;
    let hash = format!("{:x}", digest.finalize());

    let step = clock_step();
    let config = Config {
        warmups,
        samples,
        step: step.as_ref().copied().unwrap_or(0),
    };
    let clock_ready = || {
        step.as_ref().map(|_| ()).map_err(|error| Failure {
            operation: error.operation,
            error: error.error.raw_os_error().map_or_else(
                || io::Error::other(error.error.to_string()),
                io::Error::from_raw_os_error,
            ),
        })
    };
    let cpu = workload(ops[0], |raw| {
        clock_ready()?;
        let checksum = std::cell::Cell::new(0);
        let expected = expected_cpu(ops[0]);
        measure(
            &config,
            || {
                let mut value = black_box(SEED);
                for _ in 0..ops[0] {
                    value = black_box(value)
                        .wrapping_mul(MULTIPLIER)
                        .wrapping_add(INCREMENT);
                }
                checksum.set(black_box(value));
                Ok(())
            },
            || {
                if checksum.get() != expected {
                    return Err(invalid("CPU checksum", "checksum mismatch"));
                }
                Ok(())
            },
            raw,
        )
    });
    let syscall = workload(ops[1], |raw| {
        clock_ready()?;
        measure(
            &config,
            || {
                for _ in 0..ops[1] {
                    if checked(unsafe { libc::syscall(libc::SYS_getpid) }, "getpid")? == 0 {
                        return Err(invalid("getpid", "returned PID zero"));
                    }
                }
                Ok(())
            },
            || Ok(()),
            raw,
        )
    });
    let filesystem = workload(ops[2], |raw| {
        clock_ready()?;
        measure(
            &config,
            || {
                for _ in 0..ops[2] {
                    let fd =
                        unsafe { libc::openat(libc::AT_FDCWD, input.as_ptr(), libc::O_RDONLY) };
                    checked(fd.into(), "openat")?;
                    close(fd)?;
                }
                Ok(())
            },
            || Ok(()),
            raw,
        )
    });
    let mut report = json!({
        "schema": 1, "binary_sha256": hash, "architecture": env::consts::ARCH,
        "filesystem": args[2], "fixture": args[1], "warmups": warmups,
        "sample_count": samples, "observed_clock_step_ns": config.step,
        "workloads": {"cpu": cpu, "syscall": syscall, "filesystem": filesystem},
    });
    let save = |report: &Value| {
        if let Some(path) = args.get(9) {
            let temporary = format!("{path}.tmp");
            let result = std::fs::write(&temporary, report.to_string())
                .and_then(|()| std::fs::rename(&temporary, path));
            if let Err(error) = result {
                eprintln!("COMPATBENCH_REPORT_ERROR {error}");
            }
        }
    };
    report["workloads"]["ipc"] = json!({
        "status": "incomplete", "ops_per_batch": ops[3], "samples_ns": [],
    });
    save(&report);
    report["workloads"]["ipc"] = workload(ops[3], |raw| {
        clock_ready()?;
        ipc(&config, ops[3], raw)
    });
    println!("COMPATBENCH_JSON {report}");
    save(&report);
    println!("COMPATBENCH_DONE");
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("COMPATBENCH_ERROR {error}");
        std::process::exit(1);
    }
}
