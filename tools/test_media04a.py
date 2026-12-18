"""Boot disposable FAT guests and collect timed playback receipts."""
import argparse
import hashlib
import json
import re
import subprocess
import time
from pathlib import Path

from voice_recorder_qmp import Qmp

def run(options):
    out = options.out.resolve()
    out.mkdir(parents=True)
    report = {"status": "FAIL"}
    try:
        root = options.host_pixels
        for label in ("BOOT", "MEDIA"):
            subprocess.run(["mkfs.fat", "-F", "32", "-n", label, "-C", out / f"{label}.raw",
                            "65536"], check=True)
        report.update(case=options.case, fixture=options.clip, sha256=hashlib.sha256((root / options.clip).read_bytes()).hexdigest())
        for fixture in [root / options.clip, options.probe]:
            name = "VIDEO.ELF" if fixture == options.probe else "MAIN.AVI"
            subprocess.run(["mcopy", "-i", out / "MEDIA.raw", fixture, f"::{name}"], check=True)
        serial = out / "serial.log"
        options_cpu = "host,migratable=off,+invtsc" if options.accel == "kvm" else "max"
        socket = out / "qmp.sock"
        command = [
            "qemu-system-x86_64", "-accel", options.accel, "-cpu", options_cpu, "-smp", str(options.cpus),
            "-m", "2048", "-display", "none", "-nic", "none", "-boot", "d", "-cdrom", str(options.iso),
            "-serial", f"file:{serial}", "-qmp", f"unix:{socket},server=on,wait=off",
            "-device", "virtio-rng-pci,disable-modern=on", "-device", "qemu-xhci,id=xhci",
            "-device", "usb-tablet,bus=xhci.0", "-audiodev", "none,id=snd0",
            "-device", "intel-hda", "-device", "hda-micro,audiodev=snd0", "-no-reboot",
        ]
        for label, address in (("BOOT", "0xa"), ("MEDIA", "0xb")):
            command.extend(["-drive", f"file={out / (label + '.raw')},format=raw,if=none,id={label},snapshot=on",
                            "-device", f"virtio-blk-pci,drive={label},disable-modern=on,addr={address}"])
        report.update(command=command, accelerator=options.accel, cpus=options.cpus,
                      iso_sha256=hashlib.sha256(options.iso.read_bytes()).hexdigest(),
                      probe_sha256=hashlib.sha256(options.probe.read_bytes()).hexdigest())
        with (out / "qemu.log").open("wb") as log, subprocess.Popen(
            command, stdout=log, stderr=subprocess.STDOUT
        ) as guest:
            def read():
                return serial.read_text(errors="replace") if serial.exists() else ""

            def wait(pattern, timeout=60):
                deadline = time.monotonic() + timeout
                while guest.poll() is None and time.monotonic() < deadline:
                    data = read()
                    if failure := re.search(r"\[M4\] FAIL[^\n]*", data):
                        raise RuntimeError(failure[0])
                    if found := re.search(pattern, data):
                        return found
                    time.sleep(0.1)
                raise RuntimeError(f"Missing {pattern!r}; QEMU exit: {guest.poll()}")

            try:
                wait(r"\[TTY\]  Login screen ready", 120)
                wait(r"\[SESSION-FOUNDATION\] SERVICE_READY PASS")
                qmp = Qmp(str(socket))
                qmp.socket.settimeout(5)
                try:
                    def key(*names):
                        qmp.call("send-key", {"keys": [{"type": "qcode", "data": name}
                                                      for name in names], "hold-time": 60})
                        time.sleep(0.20)

                    def enter(value):
                        for char in value:
                            if char.isupper():
                                key("shift", char.lower())
                            else:
                                key({"/": "slash", ".": "dot", "\n": "ret"}.get(char, char))

                    key("ret")
                    enter("root\n")
                    wait(r"\[VORTEX\] wallpaper decode ok")
                    report["desktop"] = "PASS"
                    key("meta_l", "k")
                    if options.accel == "tcg":
                        time.sleep(1)
                    enter("terminal\n")
                    wait(r"Sunlight Terminal phase=window_visible_on_screen")
                    enter("/mnt/VIDEO.ELF\n")
                    pid = wait(r"\[EXEC\] /mnt/VIDEO\.ELF fg pid=(\d+)")[1]
                    wait(r"\[M4\] start ")
                    started = time.monotonic()
                    case = options.case
                    if case == "visual":
                        report["captures"] = []
                        for index in range(48):
                            time.sleep(max(0, started + index / 10 - time.monotonic()))
                            shot = out / f"desktop-{index:02}.ppm"
                            qmp.call("screendump", {"filename": str(shot)})
                            report["captures"].append(time.monotonic() - started)
                    if case == "injected":
                        wait(r"\[M4\] injected ")
                    elif case == "cycles":
                        for count in range(1, 4):
                            time.sleep(.4)
                            key("spc")
                            wait(rf"(?:\[M4\] Paused [^\n]*[\s\S]*?){{{count}}}")
                            time.sleep(.5)
                            key("spc")
                            wait(rf"(?:\[M4\] Playing [^\n]*[\s\S]*?){{{count}}}")
                        wait(r"\[M4\] eof 1 ")
                    elif case == "restart-near":
                        time.sleep(4.6)
                        key("r")
                        wait(r"\[M4\] restart 2 ")
                        wait(r"\[M4\] eof 2 ")
                    elif case == "loop":
                        time.sleep(.5)
                        key("l")
                        wait(r"\[M4\] loop true")
                        wait(r"\[M4\] eof 11 ", 75)
                        key("l")
                        wait(r"\[M4\] loop false")
                        wait(r"\[M4\] eof 12 ")
                    elif case in ("paused", "controls", "active", "near", "close-near"):
                        time.sleep(4.65 if case in ("near", "close-near") else .65)
                        if case not in ("active", "close-near"):
                            key("spc")
                            wait(r"\[M4\] Paused ")
                            time.sleep(1)
                        if case == "controls":
                            key("right")
                            wait(r"\[M4\] step ")
                            key("spc")
                            wait(r"\[M4\] Playing ")
                            for number, button in enumerate(["home", "r", "r"], 2):
                                time.sleep(.4)
                                key(button)
                                wait(rf"\[M4\] restart {number} ")
                            wait(r"\[M4\] eof 4 ")
                            key("home")
                            wait(r"\[M4\] eof 5 ")
                        if case == "near":
                            key("spc")
                            wait(r"\[M4\] eof 1 ")
                    else:
                        wait(r"\[M4\] eof 1 ", 180)
                    report["host_elapsed"] = time.monotonic() - started
                    if case not in ("active", "paused", "close-near"):
                        time.sleep(1)
                    if case not in ("injected", "null"):
                        key("esc" if case == "paused" else "q")
                    wait(r"\[M4\] cleanup ", 120)
                    wait(rf"process_mark_finished pid={pid}\b [^\n]+ code=0")
                    report["status"] = "PASS"
                finally:
                    qmp.stream.close()
                    qmp.socket.close()
            finally:
                guest.terminate()
                guest.wait(timeout=10)
    except Exception as error:
        report["error"] = str(error)
        raise
    finally:
        (out / "results.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=lambda path: Path(path).resolve())
    parser.add_argument("probe", type=lambda path: Path(path).resolve())
    parser.add_argument("host_pixels", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--accel", choices=("kvm", "tcg"), default="kvm")
    parser.add_argument("--cpus", type=int, default=2)
    parser.add_argument("--case", default="normal")
    parser.add_argument("--clip", default="MAIN.AVI")
    run(parser.parse_args())
