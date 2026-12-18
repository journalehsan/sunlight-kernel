"""Package a release ELF or exercise it in a fresh disposable QEMU guest."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess as sp
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from voice_recorder_qmp import Qmp

QUALIFIED_WORKLOADS = ("sender", "reuse", "cross", "events", "control", "matched", "reap", "compare", "retire", "extended")
CLOCK_SELECTION = {
    "oneshot": r"source=tsc resolution_ns=1 backend=lapic-oneshot .*eligible=true",
    "periodic": r"source=tsc resolution_ns=1 backend=lapic-periodic .*reason=compatibility-override",
    "coarse": r"source=ticks resolution_ns=10000000 backend=lapic-periodic .*reason=monotonic-source-not-qualified",
}


def sha(path):
    with open(path, "rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def pack(elf, output):
    for mode in ("auto", "periodic"):
        root = output / ("iso-" + mode)
        root.mkdir()
        shutil.copytree("target/iso_root/boot/limine", root / "boot/limine")
        shutil.copyfile(elf, root / "boot/sunlight-kernel.elf")
        (root / "limine.conf").write_text(
            "timeout: 0\n\n/SunlightOS\n    protocol: limine\n"
            f"    kernel_path: boot():/boot/sunlight-kernel.elf\n    kaslr: no\n    cmdline: clockevent={mode}\n"
        )
        iso = output / (mode + ".iso")
        sp.run(["xorriso", "-as", "mkisofs", "-b", "boot/limine/limine-bios-cd.bin",
                "-no-emul-boot", "-boot-load-size", "4", "-boot-info-table",
                "--efi-boot", "boot/limine/limine-uefi-cd.bin", "-efi-boot-part",
                "--efi-boot-image", "--protective-msdos-label", "-o", iso, root], check=True)
        sp.run(["target/limine/bin/limine", "bios-install", iso], check=True)
    (output / "elf.sha256").write_text(sha(elf) + "\n")


def run(opt):
    out = opt.out.resolve()
    out.mkdir(parents=True)
    report = {"status": "FAIL", "cpus": opt.cpus, "accel": opt.accel, "firmware": opt.firmware, "workload": opt.workload}
    try:
        for label in ("BOOT", "MEDIA"):
            sp.run(["mkfs.fat", "-F", "32", "-n", label, "-C", out / (label + ".raw"), "65536"], check=True)
        for source, dest in [(opt.probe, "HR06.ELF"), (opt.shutdown, "S5.ELF")]:
            sp.run(["mcopy", "-i", out / "MEDIA.raw", source, "::" + dest], check=True)
        socket = out / "qmp.sock"
        serial = out / "serial.log"
        cpu = "max" if opt.accel == "tcg" else "host,migratable=off," + ("-invtsc" if opt.coarse else "+invtsc")
        command = [
            "qemu-system-x86_64", "-accel", opt.accel, "-cpu", cpu, "-smp", str(opt.cpus),
            "-m", "2048", "-display", "none", "-nic", "none", "-boot", "d", "-cdrom", str(opt.iso),
            "-serial", "file:" + str(serial), "-qmp", f"unix:{socket},server=on,wait=off",
            "-device", "virtio-rng-pci,disable-modern=on", "-device", "qemu-xhci,id=xhci",
            "-device", "usb-tablet,bus=xhci.0", "-audiodev", "none,id=snd0",
            "-device", "intel-hda", "-device", "hda-micro,audiodev=snd0", "-no-reboot",
        ]
        for label, addr in (("BOOT", "0xa"), ("MEDIA", "0xb")):
            command += ["-drive", f"file={out / (label + '.raw')},format=raw,if=none,id={label},snapshot=on",
                        "-device", f"virtio-blk-pci,drive={label},disable-modern=on,addr={addr}"]
        if opt.firmware == "ovmf":
            firmware = "/usr/share/edk2/x64/OVMF.4m.fd"
            command += ["-machine", "q35", "-bios", firmware]
            report["firmware_sha256"] = sha(firmware)
        report.update(command=command, cpu=cpu, iso_sha256=sha(opt.iso), probe_sha256=sha(opt.probe))
        with (out / "qemu.log").open("wb") as log, sp.Popen(command, stdout=log, stderr=sp.STDOUT) as guest:
            def read():
                return serial.read_text(errors="replace") if serial.exists() else ""

            def check_fault(data, strict=False):
                pattern = r"(?:\[FAULT\] (?:#(?:0|6|8|13)\b|Page Fault at )|\[KERNEL PANIC\]|\[KCRASH\])[^\n]*" if strict else r"\[FAULT\] #13 [^\n]+"
                if fault := re.search(pattern, data):
                    report["fault"] = fault[0]
                    raise RuntimeError(fault[0])

            def wait(pattern, timeout=60, offset=0):
                end = time.monotonic() + timeout
                while time.monotonic() < end:
                    data = read()
                    if opt.strict_health or opt.workload in (*QUALIFIED_WORKLOADS, "desktop"):
                        check_fault(data, opt.strict_health)
                    if failure := re.search(
                        r"(?:HR06A FAIL|\[KERNEL PANIC\]|authenticated source acquisition failed: /mnt/HR06\.ELF)[^\n]*",
                        data,
                    ):
                        raise RuntimeError(failure[0])
                    if found := re.search(pattern, data[offset:]):
                        return found
                    if guest.poll() is not None:
                        break
                    time.sleep(0.1)
                raise RuntimeError(f"missing {pattern!r}, QEMU exit={guest.poll()}")

            try:
                wait(r"\[TTY\]  Login screen ready", 120)
                wait(r"\[SESSION-FOUNDATION\] SERVICE_READY PASS")
                qmp = Qmp(str(socket))
                qmp.socket.settimeout(5)
                try:
                    def key(*keys):
                        qmp.call("send-key", {"keys": [{"type": "qcode", "data": name} for name in keys], "hold-time": 60})
                        time.sleep(0.20)

                    def enter(value):
                        for char in value:
                            if char.isupper():
                                key("shift", char.lower())
                            else:
                                key({"/": "slash", ".": "dot", " ": "spc", "\n": "ret"}.get(char, char))

                    key("ret")
                    enter("root\n")
                    wait(r"\[VORTEX\] wallpaper decode ok")
                    report["desktop"] = "PASS"
                    selection = opt.expected_clock or ("oneshot" if opt.workload in QUALIFIED_WORKLOADS else None)
                    if selection:
                        report["selection"] = wait(r"\[CLOCKEVENT\] " + CLOCK_SELECTION[selection] + r"[^\n]*", 1)[0]
                    key("meta_l", "k")
                    if opt.accel == "tcg":
                        time.sleep(1)
                    enter("terminal\n")
                    wait(r"Sunlight Terminal phase=window_visible_on_screen")
                    report["terminal"] = "PASS"
                    if opt.workload != "desktop":
                        report["launches"] = []
                        for mode in ([opt.workload, opt.relaunch] if opt.relaunch else [opt.workload]):
                            offset = len(read())
                            launch = {"workload": mode}
                            report["launches"].append(launch)
                            enter("/mnt/HR06.ELF" + (" " + mode if mode else "") + "\n")
                            pid = wait(r"\[EXEC\] /mnt/HR06\.ELF fg pid=(\d+)", offset=offset)[1]
                            launch["pid"] = int(pid)
                            wait(r"HR06A done", 150, offset=offset)
                            launch["probe_complete"] = True
                            wait(rf"process_mark_finished pid={pid}\b [^\n]+ code=0", offset=offset)
                            report["probe_exit"] = launch["exit"] = 0
                            wait(rf"process_reaped pid={pid}\b", offset=offset)
                            launch["reaped"] = True
                    enter("/mnt/S5.ELF\n")
                    report["shutdown_requested"] = True
                    try:
                        report["shutdown_exit"] = guest.wait(timeout=30)
                    finally:
                        check_fault(read(), opt.strict_health)
                    report["guest_s5"] = "[ACPI] Writing S5" in read()
                    if report["shutdown_exit"] or not report["guest_s5"]:
                        raise RuntimeError("clean guest shutdown not observed")
                    report["status"] = "PASS"
                finally:
                    qmp.stream.close()
                    qmp.socket.close()
            finally:
                if guest.poll() is None:
                    guest.terminate()
                report["qemu_exit"] = guest.wait(timeout=10)
    except Exception as error:
        report["error"] = str(error)
        raise
    finally:
        (out / "results.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="action", required=True)
    pack_args = modes.add_parser("pack")
    pack_args.add_argument("elf", type=Path)
    pack_args.add_argument("out", type=Path)
    run_args = modes.add_parser("run")
    for option in ("out", "iso", "probe"):
        run_args.add_argument(option, type=Path)
    run_args.add_argument("--cpus", type=int, default=2)
    run_args.add_argument("--accel", choices=["kvm", "tcg"], default="kvm")
    run_args.add_argument("--firmware", choices=["bios", "ovmf"], default="bios")
    run_args.add_argument("--coarse", action="store_true")
    run_args.add_argument("--strict-health", action="store_true")
    run_args.add_argument("--expected-clock", choices=CLOCK_SELECTION)
    run_args.add_argument("--relaunch", choices=["reap"])
    run_args.add_argument("--workload", choices=[
        "diag", "freeze", "jump", "load", "settle", "processes", "fifo", "stress", "cadence", "early",
        *QUALIFIED_WORKLOADS, "desktop",
    ])
    run_args.add_argument("--shutdown", type=Path, default=Path("target/time-hr-05f/apps/shutdown"))
    opt = parser.parse_args()
    if opt.action == "pack":
        opt.out.mkdir(parents=True)
        pack(opt.elf, opt.out)
    else:
        run(opt)
