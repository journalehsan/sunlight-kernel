use std::env;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;

struct EmbeddedBinary<'a> {
    package: &'a str,
    output: &'a str,
    rustflags: &'a str,
    args: &'a [&'a str],
}

fn main() {
    if env::var("TARGET").as_deref() == Ok("x86_64-unknown-none") {
        println!("cargo:rustc-link-arg-bin=sunlight-kernel=--build-id=sha1");
        println!("cargo:rerun-if-changed=src/arch/x86_64/linker.ld");
    }
    let mut features: Vec<_> = env::vars_os()
        .filter_map(|(key, _)| key.to_str()?.strip_prefix("CARGO_FEATURE_").map(str::to_ascii_lowercase))
        .collect();
    features.sort();
    println!("cargo:rustc-env=KERNEL_FEATURES={}", features.join(","));
    println!("cargo:rustc-env=KERNEL_PROFILE={}", env::var("PROFILE").unwrap());
    println!("cargo:rustc-check-cfg=cfg(time_hr_production)");
    if env::var("PROFILE").as_deref() == Ok("release")
        && env::var_os("CARGO_FEATURE_TIME_HR_ONESHOT").is_none()
        && env::var_os("CARGO_FEATURE_TIME_HR_TEST").is_none()
    {
        println!("cargo:rustc-cfg=time_hr_production");
    }
    println!("cargo:rerun-if-env-changed=SUNLIGHT_COMPATBENCH_ELF");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_INPUT_DIAGNOSTICS");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_USB_RUNTIME");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_USB_VFS_READ");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_USB_VFS_FAULT_PROBES");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_USB_VFS_CONTENDER");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_USB_VFS_PREFLIGHT");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_USB_VFS_WRITABLE_FAT");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_USB_PROVISION");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_USB_ACTIVE_TEST");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_USB_RETIREMENT_TEST");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_USB_WRAP_TEST");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_USB_WRAP_CLASS");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_USB_SHORT_TEST");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_USB_WRITE_TEST");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_USB_DIAG_LBA");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_USB_DIAG_BLOCKS");
    println!("cargo:rerun-if-changed=../sunlight-block/src/usb_msc.rs");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_QT18_CENSUS");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_QT27");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_QT27_CASE");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_QT19_TRACE");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_QT19_SHUTDOWN_AFTER_CYCLES");
    if let Some(path) = env::var_os("SUNLIGHT_COMPATBENCH_ELF") {
        println!("cargo:rerun-if-changed={}", Path::new(&path).display());
    }
    println!("cargo:rerun-if-env-changed=SUNLIGHT_NATIVE_C_MANIFEST");
    if env::var_os("CARGO_FEATURE_NATIVE_C_GUEST").is_some() {
        let manifest = env::var("SUNLIGHT_NATIVE_C_MANIFEST")
            .expect("native_c_guest requires tools/native-c/guest.py");
        println!("cargo:rerun-if-changed={manifest}");
        for name in ["SUNLIGHT_NATIVE_C_VFS", "SUNLIGHT_NATIVE_C_RUNNER"] {
            println!("cargo:rerun-if-env-changed={name}");
            let source = env::var(name).expect("native C support binary");
            println!("cargo:rerun-if-changed={source}");
            if name == "SUNLIGHT_NATIVE_C_VFS" {
                fs::copy(source, PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("sunlight-vfs-server"))
                    .expect("copy native C VFS support binary");
            }
        }
        return;
    }
    if env::var_os("CARGO_FEATURE_SFS5B4_TEST").is_some() {
        let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("..");
        let input = root.join("tools/helios-probes/sfs5b4-probe.S");
        let out = PathBuf::from(env::var("OUT_DIR").unwrap());
        println!("cargo:rerun-if-changed={}", input.display());
        assert!(Command::new("as")
            .args(["--64", "-o"])
            .arg(out.join("sfs5b4-probe.o"))
            .arg(input)
            .status()
            .unwrap()
            .success());
        assert!(Command::new("ld")
            .args(["-nostdlib", "-static", "-Ttext=0x400000", "-o"])
            .arg(out.join("sfs5b4-probe.elf"))
            .arg(out.join("sfs5b4-probe.o"))
            .status()
            .unwrap()
            .success());
    }
    if env::var_os("CARGO_FEATURE_NATIVE_DOORBELL_TEST").is_some() {
        let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("..");
        let input = root.join("tools/helios-probes/doorbell-probe.S");
        let out = PathBuf::from(env::var("OUT_DIR").unwrap());
        println!("cargo:rerun-if-changed={}", input.display());
        assert!(Command::new("as")
            .args(["--64", "-o"])
            .arg(out.join("doorbell-probe.o"))
            .arg(input)
            .status()
            .unwrap()
            .success());
        assert!(Command::new("ld")
            .args(["-nostdlib", "-static", "-Ttext=0x400000", "-o"])
            .arg(out.join("doorbell-probe.elf"))
            .arg(out.join("doorbell-probe.o"))
            .status()
            .unwrap()
            .success());
    }
    if env::var_os("CARGO_FEATURE_CAP_ISSUANCE_TEST").is_some() {
        let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("..");
        for fixture in ["capability-probe", "exec-r2"] {
            let input = root.join(format!("tools/helios-probes/{fixture}.S"));
            let out = PathBuf::from(env::var("OUT_DIR").unwrap());
            println!("cargo:rerun-if-changed={}", input.display());
            let mut assembler = Command::new("as");
            if fixture == "capability-probe"
                && env::var_os("CARGO_FEATURE_SYSCALL_STACK_AUTH_TEST").is_some()
            {
                assembler.args(["--defsym", "T1AUTH=1"]);
            }
            assert!(assembler
                .args(["--64", "-o"])
                .arg(out.join(format!("{fixture}.o")))
                .arg(input)
                .status()
                .unwrap()
                .success());
            assert!(Command::new("ld")
                .args(["-nostdlib", "-static", "-Ttext=0x400000", "-o"])
                .arg(out.join(format!("{fixture}.elf")))
                .arg(out.join(format!("{fixture}.o")))
                .status()
                .unwrap()
                .success());
        }
    }
    if env::var_os("CARGO_FEATURE_SCHEDULER_B_TEST").is_some()
        || env::var_os("CARGO_FEATURE_REMOTE_WAKE_TEST").is_some()
        || env::var_os("CARGO_FEATURE_PIN_RELEASE_TEST").is_some()
    {
        let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("..");
        let input = root.join("tools/helios-probes/scheduler-probe.S");
        let out = PathBuf::from(env::var("OUT_DIR").unwrap());
        println!("cargo:rerun-if-changed={}", input.display());
        let mut assembler = Command::new("as");
        if env::var_os("CARGO_FEATURE_SYSCALL_STACK_TEST").is_some() {
            println!("cargo:rerun-if-changed=../tools/helios-probes/syscall-stack-control.inc");
            assembler.args(["--defsym", "T1=1"]);
        }
        assert!(assembler
            .current_dir(&root)
            .args(["--64", "-o"])
            .arg(out.join("scheduler-probe.o"))
            .arg(input)
            .status()
            .unwrap()
            .success());
        assert!(Command::new("ld")
            .args(["-nostdlib", "-static", "-Ttext=0x400000", "-o"])
            .arg(out.join("scheduler-probe.elf"))
            .arg(out.join("scheduler-probe.o"))
            .status()
            .unwrap()
            .success());
    }
    if env::var_os("CARGO_FEATURE_SYSCALL_STACK_TEST").is_some() {
        let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("..");
        let out = PathBuf::from(env::var("OUT_DIR").unwrap());
        let input = root.join("tools/helios-probes/syscall-linux-completion-probe.S");
        println!("cargo:rerun-if-changed={}", input.display());
        assert!(Command::new("as")
            .args(["--64", "-o"])
            .arg(out.join("syscall-linux-completion.o"))
            .arg(input)
            .status()
            .unwrap()
            .success());
        assert!(Command::new("ld")
            .args(["-nostdlib", "-static", "-Ttext=0x400000", "-o"])
            .arg(out.join("syscall-linux-completion.elf"))
            .arg(out.join("syscall-linux-completion.o"))
            .status()
            .unwrap()
            .success());
    }
    if env::var_os("CARGO_FEATURE_ATOMIC_FUTEX_TEST").is_some()
        && env::var("PROFILE").as_deref() == Ok("debug")
    {
        let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("..");
        let out = PathBuf::from(env::var("OUT_DIR").unwrap());
        let probe = if env::var_os("CARGO_FEATURE_FUTEX_LIFECYCLE_TEST").is_some() {
            "tools/helios-probes/futex-lifecycle-probe.rs"
        } else {
            "tools/helios-probes/atomic-futex-probe.rs"
        };
        println!("cargo:rerun-if-changed=../{probe}");
        assert!(
            Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
                .arg(root.join(probe))
                .args([
                    "--edition=2021",
                    "--target=x86_64-unknown-none",
                    "-Cpanic=abort",
                    "-Copt-level=2",
                    "-Crelocation-model=static",
                    "-Clink-arg=-Tservices/user-space.ld",
                    "-o"
                ])
                .arg(out.join("t4a.elf"))
                .current_dir(&root)
                .status()
                .unwrap()
                .success()
        );
    }
    if env::var_os("CARGO_FEATURE_THREAD_MIGRATION_TEST").is_some()
        && env::var("PROFILE").as_deref() == Ok("debug")
    {
        let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("..");
        let out = PathBuf::from(env::var("OUT_DIR").unwrap());
        println!("cargo:rerun-if-changed=../tools/helios-probes/thread-migration-probe.S");
        assert!(Command::new("as")
            .args(["--64", "-o"])
            .arg(out.join("t3r.o"))
            .arg(root.join("tools/helios-probes/thread-migration-probe.S"))
            .status()
            .unwrap()
            .success());
        assert!(Command::new("ld")
            .args(["-nostdlib", "-static", "-Ttext=0x400000", "-o"])
            .arg(out.join("t3r.elf"))
            .arg(out.join("t3r.o"))
            .status()
            .unwrap()
            .success());
    }
    println!("cargo:rerun-if-env-changed=SUNLIGHT_T2R_CASE");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_T2R_WINNER");
    if env::var_os("CARGO_FEATURE_THREAD_LIFECYCLE_RACE_TEST").is_some() {
        let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("..");
        let out = PathBuf::from(env::var("OUT_DIR").unwrap());
        println!("cargo:rerun-if-changed=../tools/helios-probes/thread-lifecycle-race-probe.S");
        assert!(Command::new("as")
            .args(["--64", "-o"])
            .arg(out.join("t2r.o"))
            .arg(root.join("tools/helios-probes/thread-lifecycle-race-probe.S"))
            .status()
            .unwrap()
            .success());
        assert!(Command::new("ld")
            .args(["-nostdlib", "-static", "-Ttext=0x400000", "-o"])
            .arg(out.join("t2r.elf"))
            .arg(out.join("t2r.o"))
            .status()
            .unwrap()
            .success());
    }
    if env::var_os("CARGO_FEATURE_THREAD_ADMISSION_TEST").is_some() {
        let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("..");
        let out = PathBuf::from(env::var("OUT_DIR").unwrap());
        println!("cargo:rerun-if-changed=../tools/helios-probes/thread-admission-probe.S");
        for (name, linux) in [("t2-native", false), ("t2-linux", true)] {
            let mut assembler = Command::new("as");
            if linux {
                assembler.args(["--defsym", "LINUX=1"]);
            }
            assert!(assembler
                .arg("--64")
                .arg(root.join("tools/helios-probes/thread-admission-probe.S"))
                .arg("-o")
                .arg(out.join(format!("{name}.o")))
                .status()
                .unwrap()
                .success());
            assert!(Command::new("ld")
                .args(["-nostdlib", "-static", "-Ttext=0x400000", "-o"])
                .arg(out.join(format!("{name}.elf")))
                .arg(out.join(format!("{name}.o")))
                .status()
                .unwrap()
                .success());
        }
    }
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("missing manifest dir"));
    let workspace_root = manifest_dir
        .parent()
        .expect("kernel should live one directory below workspace root");
    let target_dir = workspace_root.join("target");
    let release_dir = target_dir.join("x86_64-unknown-none").join("release");
    let scratch_target_dir = target_dir.join("embedded-build");

    // SVG theme consumers link native std. Build in the independent scratch
    // directory so nested Cargo cannot deadlock on this kernel build's lock.
    for input in [
        "tools/build_svg_apps.sh",
        "tools/build_native_std.sh",
        "tools/native-std",
        "tools/targets/x86_64-sunlightos.json",
        "sunlight-ui",
        "sunlight-libc",
        "sunlight-files",
        "services/sunlight-vortex-shell",
        "services/sunlight-dialogd",
        "services/sunlight-control-panel",
        "docs/icons/SunlightOS",
    ] {
        println!(
            "cargo:rerun-if-changed={}",
            workspace_root.join(input).display()
        );
    }
    let svg_status = Command::new("bash")
        .arg(workspace_root.join("tools/build_svg_apps.sh"))
        .env("CARGO_TARGET_DIR", &scratch_target_dir)
        .current_dir(workspace_root)
        .status()
        .expect("invoke native SVG app builder");
    assert!(svg_status.success(), "failed to build native SVG consumers");
    for output in [
        "sunlight-vortex-shell",
        "sunlight-files",
        "sunlight-dialogd",
        "sunlight-dialog",
        "control-panel",
    ] {
        let source = scratch_target_dir
            .join("x86_64-sunlightos/release")
            .join(output);
        let dest = target_dir.join("x86_64-sunlightos/release").join(output);
        let bytes = fs::read(&source).expect("read native SVG application");
        assert_eq!(&bytes[..4], b"\x7fELF");
        assert_eq!(bytes[7], 0, "native SVG apps must use ELFOSABI_NONE");
        assert_ne!(
            &bytes[9..15],
            b"HLNX01",
            "native SVG apps must not use Helios"
        );
        if fs::read(&dest).ok().as_deref() != Some(bytes.as_slice()) {
            fs::create_dir_all(dest.parent().unwrap()).expect("create native output directory");
            fs::copy(source, &dest).expect("stage native SVG application");
        }
    }

    for input in [
        "rappid-rabbit",
        "golden-fish",
        "vendor/tl",
        "tools/build_rappid_rabbit.sh",
    ] {
        println!(
            "cargo:rerun-if-changed={}",
            workspace_root.join(input).display()
        );
    }
    println!("cargo:rerun-if-env-changed=SUNLIGHT_ACCOUNT_FIXTURE");
    let mut rabbit_command = Command::new("bash");
    if env::var_os("SUNLIGHT_ACCOUNT_FIXTURE").is_some() {
        rabbit_command.args([
            workspace_root
                .join("tools/build_rappid_rabbit.sh")
                .to_str()
                .unwrap(),
            "--features",
            "js-dom-fixture",
        ]);
    } else {
        rabbit_command.arg(workspace_root.join("tools/build_rappid_rabbit.sh"));
    }
    let rabbit_status = rabbit_command
        .env("CARGO_TARGET_DIR", &scratch_target_dir)
        .current_dir(workspace_root)
        .status()
        .expect("invoke native Rabbit builder");
    assert!(rabbit_status.success(), "failed to build native Rabbit");
    let rabbit_source = scratch_target_dir.join("x86_64-sunlightos/release/rappid-rabbit");
    let rabbit_dest = target_dir.join("x86_64-sunlightos/release/rappid-rabbit");
    fs::create_dir_all(rabbit_dest.parent().unwrap()).expect("create native Rabbit directory");
    fs::copy(rabbit_source, rabbit_dest).expect("stage native Rabbit");

    // Wise Owl brain is a std userland service. Its shared library can still
    // be used by freestanding clients such as the graphical console.
    for input in ["wiseowl-brain", "tools/build_wiseowl_brain.sh"] {
        println!(
            "cargo:rerun-if-changed={}",
            workspace_root.join(input).display()
        );
    }
    let brain_outputs = ["wiseowl-braind", "wiseowl-brainctl"];
    let brain_release = target_dir.join("x86_64-sunlightos/release");
    for output in brain_outputs {
        println!(
            "cargo:rerun-if-changed={}",
            brain_release.join(output).display()
        );
    }
    // Preserve the binaries prepared by tools/test.sh with gate features.
    // Standalone kernel builds prepare missing or invalid artifacts.
    if brain_outputs
        .iter()
        .any(|output| !userspace_elf_looks_valid(&brain_release.join(output)))
    {
        let brain_status = Command::new("bash")
            .arg(workspace_root.join("tools/build_wiseowl_brain.sh"))
            .env("CARGO_TARGET_DIR", &scratch_target_dir)
            .current_dir(workspace_root)
            .status()
            .expect("invoke native Wise Owl brain builder");
        assert!(
            brain_status.success(),
            "failed to build native Wise Owl brain"
        );
        fs::create_dir_all(&brain_release).expect("create native brain output directory");
        for output in brain_outputs {
            let source = scratch_target_dir
                .join("x86_64-sunlightos/release")
                .join(output);
            fs::copy(source, brain_release.join(output)).expect("stage native Wise Owl brain");
        }
    }

    // Yazi is embedded unconditionally; ordinary kernel builds must prepare it
    // too, rather than relying on a previous Yazi-specific test run.
    let yazi_script = workspace_root.join("tools/build_yazi.sh");
    let yazi_path = target_dir.join("x86_64-unknown-linux-musl/release/yazi");
    let yazi_baseline = target_dir.join("yazi-v26.9.1/yazi-x86_64-unknown-linux-musl/yazi");
    println!("cargo:rerun-if-changed={}", yazi_script.display());
    println!("cargo:rerun-if-changed={}", yazi_path.display());
    let needs_yazi_baseline = env::var_os("CARGO_FEATURE_KEY_INJECT").is_some();
    if needs_yazi_baseline {
        println!("cargo:rerun-if-changed={}", yazi_baseline.display());
    }
    if !yazi_path.is_file() || (needs_yazi_baseline && !yazi_baseline.is_file()) {
        println!("cargo:warning=prebuilding embedded binary yazi for kernel");
        let status = Command::new("bash")
            .arg(&yazi_script)
            .current_dir(workspace_root)
            .status()
            .expect("failed to invoke Yazi builder");
        assert!(
            status.success(),
            "failed to build embedded Yazi; see tools/build_yazi.sh output above"
        );
    }

    // The desktop advertises Document Viewer even when no renderer is enabled.
    // Package its existing UI/client executable independently of MuPDF/Hayro.
    let viewer_script = workspace_root.join("tools/build_docview.sh");
    for input in [
        "tools/build_docview.sh",
        "tools/stamp_helios_elf.sh",
        "sunlight-docview",
        "sunlight-docserv/src/client.rs",
        "sunlight-docserv/src/ipc.rs",
        "sunlight-ui",
        "sunlight-dialogs",
        "ipc",
    ] {
        println!(
            "cargo:rerun-if-changed={}",
            workspace_root.join(input).display()
        );
    }
    let native_viewer = env::var_os("CARGO_FEATURE_NATIVE_DOCUMENT_VIEWER").is_some();
    let viewer_dest = target_dir.join(if native_viewer {
        "x86_64-sunlightos/release/sunlight-docview"
    } else {
        "x86_64-unknown-linux-musl/release/sunlight-docview"
    });
    // Explicit legacy/UI smoke builds supply their own viewer features. Preserve
    // that artifact; default builds always refresh the standalone UI/client.
    if env::var_os("CARGO_FEATURE_DOCUMENT_VIEWER").is_none() {
        let viewer_status = Command::new("bash")
            .arg(&viewer_script)
            .env("CARGO_TARGET_DIR", &scratch_target_dir)
            .env_remove("DOCVIEW_FEATURES")
            .current_dir(workspace_root)
            .status()
            .expect("failed to invoke document viewer builder");
        assert!(
            viewer_status.success(),
            "failed to build document viewer UI"
        );
        let viewer_source =
            scratch_target_dir.join("x86_64-unknown-linux-musl/release/sunlight-docview");
        let viewer_bytes = fs::read(&viewer_source).expect("missing built document viewer");
        assert_helios_elf(&viewer_source, &viewer_bytes);
        if fs::read(&viewer_dest).ok().as_deref() != Some(viewer_bytes.as_slice()) {
            fs::create_dir_all(viewer_dest.parent().unwrap())
                .expect("create viewer artifact directory");
            fs::copy(&viewer_source, &viewer_dest).expect("copy document viewer artifact");
        }
    }
    let viewer_bytes =
        fs::read(&viewer_dest).expect("missing document viewer; run bash tools/build_docview.sh");
    if native_viewer {
        assert_eq!(&viewer_bytes[..4], b"\x7fELF");
        assert_eq!(viewer_bytes[7], 0, "native viewer must use ELFOSABI_NONE");
        assert_ne!(
            &viewer_bytes[9..15],
            b"HLNX01",
            "native viewer must not have a Helios stamp"
        );
    } else {
        assert_helios_elf(&viewer_dest, &viewer_bytes);
    }
    println!("cargo:rerun-if-changed={}", viewer_dest.display());

    // Renderer artifacts retain their actual native/Helios personality.
    if env::var_os("CARGO_FEATURE_DOCUMENT_SERVICE").is_some() {
        let native = env::var_os("CARGO_FEATURE_NATIVE_DOCUMENT_SERVICE").is_some();
        let path = target_dir.join(if native {
            "x86_64-sunlightos/release/sunlight-docserv"
        } else {
            "x86_64-unknown-linux-musl/release/sunlight-docserv"
        });
        println!("cargo:rerun-if-changed={}", path.display());
        let bytes = fs::read(&path).unwrap_or_else(|err| {
            panic!("missing renderer {}: {err}; run bash tools/build_docserv.sh (or set DOCSERV_BACKEND=mupdf-legacy for the legacy feature)", path.display())
        });
        if native {
            assert_eq!(&bytes[..4], b"\x7fELF");
            assert_eq!(bytes[7], 0, "native Hayro must use ELFOSABI_NONE");
            assert_ne!(
                &bytes[9..15],
                b"HLNX01",
                "native Hayro must not be stamped as Helios"
            );
        } else {
            assert_helios_elf(&path, &bytes);
        }
    }

    if env::var_os("CARGO_FEATURE_NATIVE_STD_PROBE").is_some() {
        println!(
            "cargo:rerun-if-changed={}",
            workspace_root
                .join("tools/native-std-probe/target/x86_64-sunlightos/release/native-fp-probe")
                .display()
        );
    }

    let build_timestamp = build_timestamp();
    println!("cargo:rustc-env=SUNLIGHT_BUILD_TIMESTAMP={build_timestamp}");
    println!("cargo:rerun-if-env-changed=SUNLIGHT_APP_OBSERVE");
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");

    let service_rustflags = "-C link-arg=-Tservices/user-space.ld -C relocation-model=static";
    for input in [
        "Cargo.toml", "Cargo.lock", ".cargo", "rust-toolchain.toml", "services/user-space.ld",
        "services/vfs_server", "sunlight-fs", "sunlight-mm", "sunlight-fat",
        "sunlight-block", "sunlight-libc", "ipc", "assets", "docs/images/Samples",
        "Git.sunapp",
    ] {
        println!("cargo:rerun-if-changed={}", workspace_root.join(input).display());
    }
    let tls_rustflags = concat!(
        "-C link-arg=-Tservices/user-space.ld -C relocation-model=static ",
        "--cfg aes_force_soft ",
        "--cfg polyval_force_soft ",
        "--cfg poly1305_force_soft ",
        "--cfg chacha20_force_soft ",
        "--cfg curve25519_dalek_backend=\"serial\""
    );

    if env::var_os("CARGO_FEATURE_VFS_L1C_1_TEST").is_some() {
        let feature = if env::var_os("CARGO_FEATURE_VFS_C1A_TEST").is_some() {
            "vfs-c1a-test"
        } else if env::var_os("CARGO_FEATURE_VFS_D2B_TEST").is_some() {
            "vfs-d2b-test"
        } else if env::var_os("CARGO_FEATURE_VFS_D2A_TEST").is_some() {
            "vfs-d2a-test"
        } else if env::var_os("CARGO_FEATURE_VFS_D1B_TEST").is_some() {
            "vfs-d1b-test"
        } else if env::var_os("CARGO_FEATURE_VFS_L1C_FILE_IPC_TEST").is_some() {
            "vfs-l1c-file-ipc-test"
        } else if env::var_os("CARGO_FEATURE_VFS_L1C_PARENT_LIFECYCLE_TEST").is_some() {
            "vfs-l1c-parent-lifecycle-test"
        } else if env::var_os("CARGO_FEATURE_VFS_L1C_R3_TEST").is_some() {
            "vfs-l1c-r3-test"
        } else if env::var_os("CARGO_FEATURE_VFS_L1C_R2_TEST").is_some() {
            "vfs-l1c-r2-test"
        } else if env::var_os("CARGO_FEATURE_VFS_L1C_R1B_TEST").is_some() {
            "vfs-l1c-r1b-test"
        } else if env::var_os("CARGO_FEATURE_VFS_L1C_R1_TEST").is_some() {
            "vfs-l1c-r1-test"
        } else if env::var_os("CARGO_FEATURE_VFS_L1C_ADAPTER_ACCOUNTING_TEST").is_some() {
            "vfs-l1c-adapter-accounting-test"
        } else if env::var_os("CARGO_FEATURE_VFS_L1C_R5_TEST").is_some() {
            "vfs-l1c-r5-test"
        } else if env::var_os("CARGO_FEATURE_VFS_L1C_R4_TEST").is_some() {
            "vfs-l1c-r4-test"
        } else if env::var_os("CARGO_FEATURE_VFS_L1C_2_TEST").is_some() {
            "vfs-l1c-2-test"
        } else {
            "vfs-l1c-1-test"
        };
        let feature = if env::var_os("CARGO_FEATURE_VFS_L1C_ADAPTER_ACCOUNTING_TEST").is_some()
            && !matches!(feature, "vfs-l1c-adapter-accounting-test" | "vfs-l1c-parent-lifecycle-test" | "vfs-l1c-file-ipc-test")
        {
            format!("{feature},vfs-l1c-adapter-accounting-test")
        } else {
            feature.to_owned()
        };
        println!("cargo:rerun-if-changed=../services/init");
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        if matches!(feature.as_str(), "vfs-l1c-parent-lifecycle-test" | "vfs-l1c-file-ipc-test" | "vfs-d1b-test" | "vfs-d2a-test" | "vfs-d2b-test" | "vfs-c1a-test") {
            build_package(
                workspace_root,
                &scratch_target_dir.join(&feature),
                &out,
                EmbeddedBinary {
                    package: "sunlight-init",
                    output: "vfs-stat-caller",
                    rustflags: service_rustflags,
                    args: &["--release", "--bin", "vfs-stat-caller", "--features", &format!("{feature},stat-failure-test")],
                },
            );
        }
        build_package(
            workspace_root,
            &scratch_target_dir.join(&feature),
            &out,
            EmbeddedBinary {
                package: "sunlight-init",
                output: "sunlight-init",
                rustflags: service_rustflags,
                args: &["--release", "--features", &feature],
            },
        );
    }

    if env::var_os("CARGO_FEATURE_VFS_C2E_CANDIDATE").is_some() {
        println!("cargo:rerun-if-changed=../services/secret_store_test");
        println!("cargo:rerun-if-changed=../sunlight-libc/src");
        println!("cargo:rerun-if-changed=../services/vfs_server");
        println!("cargo:rerun-if-changed=../ipc/src/vfs_rpc/file_transport.rs");
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        let mut features = String::from("vfs-c2e-candidate");
        if env::var_os("CARGO_FEATURE_VFS_C2K2B2_CANDIDATE").is_some() {
            features.push_str(",vfs-persistent-kv");
        }
        if env::var_os("CARGO_FEATURE_VFS_SHUTDOWN_DELAY_TEST").is_some() {
            features.push_str(",vfs-shutdown-delay-test");
        }
        if env::var_os("CARGO_FEATURE_VFS_BOOT_PUBLICATION_FAILURE_TEST").is_some() {
            features.push_str(",vfs-boot-publication-failure");
        }
        if env::var_os("CARGO_FEATURE_VFS_C2I1_CANDIDATE").is_some() {
            features.push_str(",vfs-c2i1-candidate");
        }
        if env::var_os("CARGO_FEATURE_VFS_C2J1B_NATIVE_TEST").is_some() {
            features.push_str(",vfs-c2j1b-native-test,sunlight-fs/vfs-c2j1b-fixture");
        }
        if env::var_os("CARGO_FEATURE_VFS_USER_DATA_FIXTURE").is_some() {
            features.push_str(",sunlight-fs/vfs-user-data-fixture");
        }
        if env::var_os("CARGO_FEATURE_BOOT_RESOURCES").is_some() {
            features.push_str(",boot-resources");
        }
        build_package(
            workspace_root,
            &scratch_target_dir.join("vfs-c2e"),
            &out,
            EmbeddedBinary {
                package: "sunlight-vfs-server",
                output: "sunlight-vfs-server",
                rustflags: service_rustflags,
                args: &["--release", "--features", &features],
            },
        );
        build_package(
            workspace_root,
            &scratch_target_dir.join("vfs-c2e"),
            &out,
            EmbeddedBinary {
                package: "secret_store_test",
                output: "secret_store_test",
                rustflags: service_rustflags,
                args: &["--release"],
            },
        );
    } else if env::var_os("CARGO_FEATURE_VFS_D1B_TEST").is_some() {
        println!("cargo:rerun-if-changed=../services/vfs_server");
        let feature = if env::var_os("CARGO_FEATURE_VFS_D2B_TEST").is_some() {
            "vfs-d2b-test"
        } else {
            "vfs-d1b-test"
        };
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        build_package(
            workspace_root,
            &scratch_target_dir.join("vfs-d1b-test"),
            &out,
            EmbeddedBinary {
                package: "sunlight-vfs-server",
                output: "sunlight-vfs-server",
                rustflags: service_rustflags,
                args: &["--release", "--features", feature],
            },
        );
    }

    if env::var_os("CARGO_FEATURE_VFS_L1C_R3_TEST").is_some() {
        println!("cargo:rerun-if-changed=../sunlight-utils");
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        build_package(
            workspace_root,
            &scratch_target_dir.join("vfs-l1c-r3-test"),
            &out,
            EmbeddedBinary {
                package: "sunlight-utils",
                output: "sunlight-utils",
                rustflags: service_rustflags,
                args: &["--release", "--bin", "sunlight-utils", "--features", "vfs-l1c-r3-test"],
            },
        );
    }

    if env::var_os("CARGO_FEATURE_ZRAM_LIFECYCLE_TEST").is_some() {
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        let fault_test = env::var_os("CARGO_FEATURE_ZRAM_FAULT_TEST").is_some();
        let pressure_test = env::var_os("CARGO_FEATURE_ZRAM_PRESSURE_TEST").is_some();
        for (package, source) in [
            ("sunlight-init", "../services/init"),
            ("sunlight-utils", "../sunlight-utils"),
        ] {
            println!("cargo:rerun-if-changed={source}");
            build_package(
                workspace_root,
                &scratch_target_dir.join("zram-lifecycle-test"),
                &out,
                EmbeddedBinary {
                    package,
                    output: package,
                    rustflags: service_rustflags,
                    args: &[
                        "--release",
                        "--bin",
                        package,
                        "--features",
                        if pressure_test {
                            "zram-pressure-test"
                        } else if fault_test && package == "sunlight-init" {
                            "zram-fault-test"
                        } else {
                            "zram-lifecycle-test"
                        },
                    ],
                },
            );
        }
    }

    if env::var_os("CARGO_FEATURE_VFS_C2J3A_CANDIDATE").is_some() {
        println!("cargo:rerun-if-changed=../services/init");
        println!("cargo:rerun-if-env-changed=SUNLIGHT_VFS_SHARED_NAMESPACE_TEST");
        let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        let native_io = env::var_os("CARGO_FEATURE_VFS_C2J3A_NATIVE_IO_TEST").is_some();
        if native_io {
            println!("cargo:rerun-if-changed=../sunlight-utils/src/bin/cat.rs");
            println!("cargo:rerun-if-changed=../sunlight-utils/src/protected_boot_io.rs");
            build_package(
                workspace_root,
                &scratch_target_dir.join("vfs-protected-boot"),
                &out,
                EmbeddedBinary {
                    package: "sunlight-utils",
                    output: "cat",
                    rustflags: service_rustflags,
                    args: &["--release", "--bin", "cat", "--features", "vfs-protected-boot-io"],
                },
            );
        }
        build_package(
            workspace_root,
            &scratch_target_dir.join("vfs-protected-boot"),
            &out,
            EmbeddedBinary {
                package: "sunlight-init",
                output: "sunlight-init",
                rustflags: service_rustflags,
                args: &["--release", "--features", if env::var_os("CARGO_FEATURE_VFS_C2K2B2_NATIVE_TEST").is_some() {
                    "vfs-persistent-kv-test"
                } else if env::var_os("CARGO_FEATURE_VFS_BOOT_PUBLICATION_FAILURE_TEST").is_some() {
                    "vfs-boot-publication-failure"
                } else if env::var_os("CARGO_FEATURE_VFS_BOOT_SERVICE_LOSS_TEST").is_some() {
                    "vfs-boot-service-loss"
                } else if native_io {
                    "vfs-protected-boot-io"
                } else {
                    "vfs-protected-boot"
                }],
            },
        );
    }
    let binaries = [
        EmbeddedBinary {
            package: "sunlight-init",
            output: "sunlight-init",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-timer-server",
            output: "sunlight-timer-server",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-swapd",
            output: "sunlight-swapd",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-kbd",
            output: "sunlight-kbd",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-mouse",
            output: "sunlight-mouse",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-usb-mouse",
            output: "sunlight-usb-mouse",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-deviced",
            output: "deviced",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "deviced"],
        },
        EmbeddedBinary {
            package: "sunlight-networkd",
            output: "networkd",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "networkd"],
        },
        EmbeddedBinary {
            package: "sunlight-powerd",
            output: "powerd",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "powerd"],
        },
        EmbeddedBinary {
            package: "sunlight-thermald",
            output: "thermald",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "thermald"],
        },
        EmbeddedBinary {
            package: "sunlight-thermald",
            output: "thermalctl",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "thermalctl"],
        },
        // vfs-server (pulls in sunlight-fs which seeds /etc/locale.conf, /etc/locale.gen etc.)
        EmbeddedBinary {
            package: "sunlight-vfs-server",
            output: "sunlight-vfs-server",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-tty-server",
            output: "sunlight-tty-server",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-net-server",
            output: "net_server",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "timezone_service",
            output: "timezone_service",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-timed",
            output: "timed",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-tz",
            output: "tzutils",
            rustflags: service_rustflags,
            args: &["--release", "--features", "tzutils", "--bin", "tzutils"],
        },
        EmbeddedBinary {
            package: "sunlightd",
            output: "sunlightd",
            rustflags: service_rustflags,
            args: match (
                env::var_os("CARGO_FEATURE_VFS_C2K2B2_CANDIDATE").is_some(),
                env::var_os("CARGO_FEATURE_DOCUMENT_SERVICE").is_some(),
                env::var_os("CARGO_FEATURE_DOCUMENT_UI_GATE").is_some(),
            ) {
                (true, _, true) => &["--release", "--features", "vfs-persistent-kv,document-ui-gate"],
                (true, true, false) => &["--release", "--features", "vfs-persistent-kv,document-service"],
                (true, false, false) => &["--release", "--features", "vfs-persistent-kv"],
                (false, _, true) => &["--release", "--features", "document-ui-gate"],
                (false, true, false) => &["--release", "--features", "document-service"],
                (false, false, false) => &["--release"],
            },
        },
        EmbeddedBinary {
            package: "rand_service",
            output: "rand_service",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "secret_store_test",
            output: "secret_store_test",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        // sunshell (includes localectl builtin; transitively builds sunlight-locale etc.)
        EmbeddedBinary {
            package: "sunshell",
            output: "sshl",
            rustflags: service_rustflags,
            args: &[
                "--features",
                "sunlight",
                "--no-default-features",
                "--release",
            ],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "sunlight-utils",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "echo",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "echo"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "cat",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "cat"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "lsblk",
            rustflags: service_rustflags,
            args: &["--bin", "lsblk", "--release"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "storagectl",
            rustflags: service_rustflags,
            args: &["--bin", "storagectl", "--release"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "pwd",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "pwd"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "true",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "true"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "false",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "false"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "basename",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "basename"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "dirname",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "dirname"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "head",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "head"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "cmp",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "cmp"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "cksum",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "cksum"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "wc",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "wc"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "cut",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "cut"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "fold",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "fold"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "expand",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "expand"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "grep",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "grep"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "sort",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "sort"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "uniq",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "uniq"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "comm",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "comm"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "tr",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "tr"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "paste",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "paste"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "join",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "join"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "printf",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "printf"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "tee",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "tee"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "nl",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "nl"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "od",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "od"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "split",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "split"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "find",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "find"],
        },
        EmbeddedBinary {
            package: "sunlight-utils",
            output: "xargs",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "xargs"],
        },
        EmbeddedBinary {
            package: "sunlight-net-utils",
            output: "sunlight-net-utils",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-top",
            output: "sunlight-top",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "memoryctl",
            output: "memoryctl",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-fetch",
            output: "fetch",
            rustflags: service_rustflags,
            args: &[
                "--features",
                "sunlightos",
                "--no-default-features",
                "--release",
            ],
        },
        EmbeddedBinary {
            package: "sunlightctl",
            output: "sunlightctl",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "mezzoctl",
            output: "mezzoctl",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-deviced",
            output: "devicectl",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "devicectl"],
        },
        EmbeddedBinary {
            package: "sunlight-deviced",
            output: "sunlight-hwinfo",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "sunlight-hwinfo"],
        },
        EmbeddedBinary {
            package: "sunlight-networkd",
            output: "networkctl",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "networkctl"],
        },
        EmbeddedBinary {
            package: "sunlight-powerd",
            output: "powerctl",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "powerctl"],
        },
        EmbeddedBinary {
            package: "sunlight-niced",
            output: "niced",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-gcd",
            output: "gcd",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-kv",
            output: "sunlight-kv",
            rustflags: service_rustflags,
            args: &[
                "--features",
                if env::var_os("CARGO_FEATURE_VFS_C2K2B2_CANDIDATE").is_some() {
                    "sunlightos,persistent-state"
                } else {
                    "sunlightos"
                },
                "--no-default-features",
                "--release",
            ],
        },
        EmbeddedBinary {
            package: "sunlight-kvctl",
            output: "sunlight-kvctl",
            rustflags: service_rustflags,
            args: &[
                "--features",
                "sunlightos",
                "--no-default-features",
                "--release",
            ],
        },
        // Wise Owl Phase 1.1: native short-term cognitive memory service + CLI.
        EmbeddedBinary {
            package: "wiseowl-memory",
            output: "wiseowl-memoryd",
            rustflags: service_rustflags,
            args: &[
                "--bin",
                "wiseowl-memoryd",
                "--features",
                "sunlightos",
                "--no-default-features",
                "--release",
            ],
        },
        EmbeddedBinary {
            package: "wiseowl-memory",
            output: "wiseowl-memoryctl",
            rustflags: service_rustflags,
            args: &[
                "--bin",
                "wiseowl-memoryctl",
                "--features",
                "sunlightos",
                "--no-default-features",
                "--release",
            ],
        },
        EmbeddedBinary {
            package: "sunlight-account-broker",
            output: "sunlight-account-broker",
            rustflags: service_rustflags,
            args: &["--features", if env::var_os("CARGO_FEATURE_VFS_C2K2B2_NATIVE_TEST").is_some() {
                "native-service,vfs-persistent-kv-test"
            } else {
                "native-service"
            }, "--release"],
        },
        EmbeddedBinary {
            package: "sunlight-tls",
            output: "sunlight-tls",
            rustflags: tls_rustflags,
            args: &[
                "--features",
                "sunlightos",
                "--no-default-features",
                "--release",
            ],
        },
        EmbeddedBinary {
            package: "certificatectl",
            output: "certificatectl",
            rustflags: service_rustflags,
            args: &[
                "--features",
                "sunlightos",
                "--no-default-features",
                "--release",
            ],
        },
        EmbeddedBinary {
            package: "sunlight-uac",
            output: "uac_service",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-display",
            output: "sunlight-display",
            rustflags: service_rustflags,
            args: if env::var_os("CARGO_FEATURE_HELIOS_WAYLAND_TEST").is_some() {
                &["--release", "--features", "helios_wayland_test"]
            } else {
                &["--release"]
            },
        },
        EmbeddedBinary {
            package: "sunlight-sessiond",
            output: "sunlight-sessiond",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-sessionctl",
            output: "sunlight-sessionctl",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        // Session Configuration Phase 1 test fixtures (short native startup apps).
        EmbeddedBinary {
            package: "sunlight-startup-fixture",
            output: "su1",
            rustflags: service_rustflags,
            args: &["--bin", "su1", "--release"],
        },
        EmbeddedBinary {
            package: "sunlight-startup-fixture",
            output: "su2",
            rustflags: service_rustflags,
            args: &["--bin", "su2", "--release"],
        },
        EmbeddedBinary {
            package: "helios-wayland-fixture",
            output: "wayland",
            rustflags: service_rustflags,
            args: &["--bin", "wayland", "--release"],
        },
        EmbeddedBinary {
            package: "sunlight-sm",
            output: "block-probe",
            rustflags: service_rustflags,
            args: &["--bin", "block-probe", "--release"],
        },
        EmbeddedBinary {
            package: "sunlight-sm",
            output: "sunlight-sm",
            rustflags: service_rustflags,
            args: &["--bin", "sunlight-sm", "--release"],
        },
        EmbeddedBinary {
            package: "sunlight-solar",
            output: "solar",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-sunsay",
            output: "sunlight-sunsay",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-zoxide",
            output: "z",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-dict",
            output: "dict",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-hangman",
            output: "hangman",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-runner",
            output: "sunlight-runner",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sun-exec",
            output: "sun-exec",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sun-open",
            output: "sun-open",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-terminal",
            output: "sunlight-terminal",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-chronos",
            output: "sunlight-chronos",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-tasks",
            output: "sunlight-tasks",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-bench",
            output: "sunbench",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-calculator",
            output: "calculator",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-welcome",
            output: "welcome",
            rustflags: service_rustflags,
            args: &["--bin", "welcome", "--release"],
        },
        EmbeddedBinary {
            package: "sunlight-widget-gallery",
            output: "widget-gallery",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-calendar",
            output: "sunlight-calendar",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-clock",
            output: "sunlight-clock",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-reminders",
            output: "sunlight-reminders",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-devices",
            output: "sunlight-devices",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-api-lab",
            output: "sunlight-api-lab",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-light-lens",
            output: "light-lens",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-voice-recorder",
            output: "voice-recorder",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "melody-mina",
            output: "melody-mina",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "mezzo",
            output: "mezzo",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "sunlight-gpu-comp",
            output: "sunlight-gpu-comp",
            rustflags: service_rustflags,
            args: &["--release", "--bin", "sunlight-gpu-comp"],
        },
        EmbeddedBinary {
            package: "sunlight-thumbd",
            output: "sunlight-thumbd",
            rustflags: service_rustflags,
            args: &["--release"],
        },
        EmbeddedBinary {
            package: "cpu-utils",
            output: "cpufeat",
            rustflags: service_rustflags,
            args: &["--release"],
        },
    ];

    if env::var_os("CARGO_FEATURE_GPU_COMP_TEST").is_some() {
        build_package(workspace_root, &scratch_target_dir, &release_dir, EmbeddedBinary {
            package: "sunlight-gpu-comp",
            output: "comp-peer",
            rustflags: service_rustflags,
            args: &["--release", "--features", "gpu-comp-test", "--bin", "comp-peer"],
        });
    }
    for bin in binaries {
        if bin.package == "sunlight-display" && env::var_os("CARGO_FEATURE_DEADLINE_CLOCK").is_some() {
            println!("cargo:rerun-if-changed=../services/sunlight-display/src");
            build_package(workspace_root, &scratch_target_dir,
                &PathBuf::from(env::var_os("OUT_DIR").unwrap()), bin);
            continue;
        }
        if bin.package == "sunlight-vfs-server" {
            if !["VFS_C2E_CANDIDATE", "VFS_D1B_TEST", "BOOT_RESOURCES", "VFS_N1J_TEST"]
                .iter()
                .any(|feature| env::var_os(format!("CARGO_FEATURE_{feature}")).is_some())
            {
                build_package(
                    workspace_root,
                    &scratch_target_dir.join("vfs-ordinary"),
                    &PathBuf::from(env::var_os("OUT_DIR").unwrap()),
                    bin,
                );
            }
            continue;
        }
        if bin.output == "storagectl" && env::var_os("CARGO_FEATURE_VFS_C2I1_CANDIDATE").is_some() {
            println!("cargo:rerun-if-changed=../sunlight-utils/src");
            build_package(
                workspace_root,
                &scratch_target_dir.join("vfs-storagectl"),
                &PathBuf::from(env::var_os("OUT_DIR").unwrap()),
                bin,
            );
            continue;
        }
        let isolated = (bin.output == "sunlightd"
            && env::var_os("CARGO_FEATURE_DOCUMENT_SERVICE").is_some())
            || (env::var_os("CARGO_FEATURE_VFS_C2K2B2_CANDIDATE").is_some()
            && matches!(bin.output, "sunlight-kv" | "sunlightd"))
            || (env::var_os("CARGO_FEATURE_VFS_C2K2B2_NATIVE_TEST").is_some()
                && bin.output == "sunlight-account-broker");
        if isolated {
            println!("cargo:rerun-if-changed=../{}/src", if bin.output == "sunlightd" {
                "services/sunlightd"
            } else {
                bin.output
            });
            build_package(
                workspace_root,
                &scratch_target_dir.join("vfs-persistent-kv"),
                &PathBuf::from(env::var_os("OUT_DIR").unwrap()),
                bin,
            );
            continue;
        }
        let path = release_dir.join(bin.output);
        if matches!(
            bin.output,
            "sunlight-gpu-comp" | "sunlight-sm" | "block-probe" | "sunlightd" | "sunlight-display" | "mezzo" | "sunlight-sessiond" | "wayland"
                | "sunlight-kbd" | "sunlight-runner" | "sunlight-mouse" | "sunlight-usb-mouse" | "sunlightctl" | "sunlight-tty-server" | "deviced"
                | "sunlight-clock"
        ) {
            println!("cargo:rerun-if-changed=../services/{}/src", bin.package);
            build_package(workspace_root, &scratch_target_dir, &release_dir, bin);
            continue;
        }
        let needs_build = !path.exists() || !userspace_elf_looks_valid(&path);
        if needs_build {
            if path.exists() {
                println!(
                    "cargo:warning=rebuilding embedded binary {} (missing or kernel-linked ELF)",
                    bin.package
                );
            }
            build_package(
                workspace_root,
                scratch_target_dir.as_path(),
                release_dir.as_path(),
                bin,
            );
        }
    }

    let probes_script = workspace_root.join("tools/build_helios_probes.sh");
    println!("cargo:rerun-if-changed={}", probes_script.display());
    println!(
        "cargo:rerun-if-changed={}",
        workspace_root.join("tools/helios-probes").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        workspace_root.join("third_party/sbase").display()
    );
    let probe_status = Command::new("bash")
        .arg(&probes_script)
        .current_dir(workspace_root)
        .status()
        .unwrap_or_else(|err| panic!("failed to invoke helios probe builder: {err}"));
    if !probe_status.success() {
        panic!("failed to build Helios Linux probes");
    }

    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/arch/x86_64/linker.ld");
}

fn build_timestamp() -> String {
    let mut command = Command::new("date");
    command.arg("-u");
    if let Ok(epoch) = env::var("SOURCE_DATE_EPOCH") {
        command.args(["-d", &format!("@{epoch}")]);
    }
    command.arg("+%Y-%m-%dT%H:%M:%SZ");
    command
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "unknown".to_owned())
}

/// Reject ELFs linked with the kernel linker script (vaddr in HHDM / -2GiB).
/// Manual `cargo build -p <svc>` without userspace RUSTFLAGS produces those
/// and previously stuck forever because build.rs only checked `exists()`.
fn userspace_elf_looks_valid(path: &Path) -> bool {
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    if bytes.len() < 64 || &bytes[0..4] != b"\x7fELF" {
        return false;
    }
    // ELF64 e_entry at offset 24, little-endian.
    if bytes.len() < 32 {
        return false;
    }
    let entry = u64::from_le_bytes(bytes[24..32].try_into().unwrap_or([0; 8]));
    // Userspace services link at 0x400000; kernel image lives in high canonical space.
    entry >= 0x400000 && entry < 0x0000_8000_0000_0000
}

fn build_package(
    workspace_root: &Path,
    scratch_target_dir: &Path,
    release_dir: &Path,
    bin: EmbeddedBinary<'_>,
) {
    println!(
        "cargo:warning=prebuilding embedded binary {} for kernel",
        bin.package
    );

    let scratch_release_dir = scratch_target_dir
        .join("x86_64-unknown-none")
        .join("release");
    fs::create_dir_all(&scratch_release_dir).expect("failed to create scratch target dir");

    let mut linker_hash = DefaultHasher::new();
    fs::read(workspace_root.join("services/user-space.ld"))
        .expect("read service linker script")
        .hash(&mut linker_hash);
    let rustflags = format!(
        "{} --cfg sunlight_service_linker_hash=\"{:016x}\"",
        bin.rustflags,
        linker_hash.finish()
    );
    let mut cmd = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    cmd.current_dir(workspace_root)
        .env("CARGO_TARGET_DIR", scratch_target_dir)
        // The parent Cargo process exports its target-specific encoded flags
        // to build scripts. Do not let those kernel linker flags override the
        // explicit user-space flags below in the child Cargo invocation.
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env("RUSTFLAGS", rustflags)
        .arg("build")
        .arg("--package")
        .arg(bin.package)
        .args(bin.args);
    if bin.output == "sunlight-display" && env::var_os("CARGO_FEATURE_DEADLINE_CLOCK").is_some() {
        cmd.args(["--features", "deadline-clock"]);
        if env::var_os("CARGO_FEATURE_DISPLAY_LATENCY").is_some() {
            cmd.args(["--features", "display-latency"]);
        }
    }
    if matches!(bin.output, "sunlightd" | "sunlight-display" | "sunlight-gpu-comp") && env::var_os("CARGO_FEATURE_GPU_COMP_TEST").is_some() {
        cmd.args(["--features", "gpu-comp-test"]);
    }

    if env::var("SUNLIGHT_INPUT_DIAGNOSTICS").as_deref() == Ok("1") {
        match bin.package {
            "sunlight-display" | "sunlight-mouse" | "sunlight-tty-server" => {
                cmd.args(["--features", "input-diagnostics"]);
            }
            "sunlight-usb-mouse" => {
                cmd.args(["--features", "usb_mouse_debug"]);
                if env::var("SUNLIGHT_USB_RETIREMENT_TEST").as_deref() == Ok("1") {
                    cmd.args(["--features", "usb_retirement_test"]);
                }
                if env::var("SUNLIGHT_USB_WRAP_TEST").as_deref() == Ok("1") {
                    cmd.args(["--features", "usb_wrap_test"]);
                }
                if env::var("SUNLIGHT_USB_SHORT_TEST").as_deref() == Ok("1") {
                    cmd.args(["--features", "usb_short_test"]);
                }
            }
            _ => {}
        }
    }

    if matches!(bin.package, "sunlight-usb-mouse" | "sunlightctl")
        && env::var("SUNLIGHT_USB_WRITE_TEST").as_deref() == Ok("1")
        && env::var("SUNLIGHT_USB_RUNTIME").as_deref() == Ok("1")
        && env::var("SUNLIGHT_USB_PROVISION").as_deref() == Ok("1")
    {
        cmd.args(["--features", "usb_write_test"]);
    }

    if bin.package == "sunlight-vfs-server" && env::var_os("SUNLIGHT_COMPATBENCH_ELF").is_some() {
        cmd.args(["--features", "sunlight-fs/compatbench"]);
    }


    let status = cmd.status().unwrap_or_else(|err| {
        panic!("failed to invoke cargo for {}: {err}", bin.package);
    });

    if !status.success() {
        panic!("failed to build embedded binary {}", bin.package);
    }

    let built_path = scratch_release_dir.join(bin.output);
    let dest_path = release_dir.join(bin.output);
    fs::create_dir_all(release_dir).expect("failed to create embedded output dir");
    fs::copy(&built_path, &dest_path).unwrap_or_else(|err| {
        panic!(
            "failed to copy embedded binary {} from {} to {}: {err}",
            bin.package,
            built_path.display(),
            dest_path.display()
        );
    });
}

fn assert_helios_elf(path: &Path, bytes: &[u8]) {
    assert!(
        bytes.starts_with(b"\x7fELF")
            && bytes.get(7) == Some(&3)
            && bytes.get(9..15) == Some(b"HLNX01".as_slice()),
        "{} is not a stamped Helios ELF; rebuild its document executable",
        path.display()
    );
}
