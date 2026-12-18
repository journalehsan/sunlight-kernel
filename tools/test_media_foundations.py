#!/usr/bin/env python3
"""Run the MEDIA-02 probe on an ordinary desktop ISO and disposable FAT disk."""

import argparse
import hashlib
import json
import re
import subprocess
import time
from pathlib import Path

from voice_recorder_qmp import Qmp


def fnv1a(payload, result=0xCBF29CE484222325):
    for byte in payload:
        result = ((result ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return result


def fixture(path, mib):
    digest = hashlib.sha256()
    with path.open("wb") as stream:
        for block in range(mib):
            payload = hashlib.shake_256(f"media02:{mib}:{block}".encode()).digest(1 << 20)
            stream.write(payload)
            digest.update(payload)
            if block == 0:
                sequential = fnv1a(memoryview(payload)[:256 * 1024])
    return {
        "size": mib << 20,
        "sha256": digest.hexdigest(),
        "seq": f"{sequential:016x}",
        "tail": f"{fnv1a(memoryview(payload)[-256 * 1024:]):016x}",
        "back": f"{fnv1a(memoryview(payload)[-12345:][:8192]):016x}",
    }


def run(iso, probe, out):
    out.mkdir(parents=True)
    image = out / "media.raw"
    boot_disk = out / "boot.raw"
    serial = out / "serial.log"
    monitor = out / "qmp.sock"
    report = {"status": "FAIL", "acceleration": "tcg", "memory_mib": 2048, "cpus": 2}
    with (out / "setup.log").open("wb") as log:
        def setup(*args):
            subprocess.run(args, stdout=log, stderr=subprocess.STDOUT, check=True)

        first, second = out / "FIRST.DAT", out / "SECOND.DAT"
        report["fixtures"] = [fixture(first, 9), fixture(second, 17)]
        setup("mkfs.fat", "-F", "32", "-n", "SUNBOOT", "-C", str(boot_disk), "65536")
        setup("mkfs.fat", "-F", "32", "-s", "8", "-n", "SUNMEDIA", "-C", str(image), "524288")
        for src, name in [(first, first.name), (second, second.name), (probe, "MEDIA.ELF")]:
            setup("mcopy", "-i", str(image), str(src), f"::{name}")
        setup("mmd", "-i", str(image), "::DIR")

    command = [
        "qemu-system-x86_64", "-accel", "tcg", "-m", "2048", "-smp", "2",
        "-display", "none", "-nic", "none", "-boot", "d", "-cdrom", str(iso),
        "-serial", f"file:{serial}", "-qmp", f"unix:{monitor},server=on,wait=off",
        "-drive", f"file={boot_disk},format=raw,if=none,id=boot,snapshot=on",
        "-device", "virtio-blk-pci,drive=boot,disable-modern=on,addr=0xa",
        "-drive", f"file={image},format=raw,if=none,id=media,snapshot=on",
        "-device", "virtio-blk-pci,drive=media,disable-modern=on,addr=0xb",
        "-device", "virtio-rng-pci,disable-modern=on",
        "-device", "qemu-xhci,id=xhci", "-device", "usb-mouse,bus=xhci.0",
        "-audiodev", "none,id=snd0", "-device", "intel-hda",
        "-device", "hda-micro,audiodev=snd0", "-no-reboot",
    ]
    report["command"] = command
    try:
        with (out / "qemu.log").open("wb") as log, subprocess.Popen(
            command, stdout=log, stderr=subprocess.STDOUT
        ) as guest:
            def wait(pattern, timeout=60):
                deadline = time.monotonic() + timeout
                while guest.poll() is None and time.monotonic() < deadline:
                    if serial.exists():
                        data = serial.read_text(errors="replace")
                        if "[MEDIA-02] FAIL" in data:
                            raise RuntimeError(data.split("[MEDIA-02] FAIL", 1)[1].splitlines()[0])
                        if match := re.search(pattern, data):
                            return match
                    time.sleep(0.2)
                raise RuntimeError(f"Missing {pattern!r}; QEMU exit: {guest.poll()}")

            try:
                wait(r"\[TTY\]  Login screen ready", 120)
                wait(r"\[AUDIOD\] ready")
                qmp = Qmp(str(monitor))
                qmp.socket.settimeout(5)
                try:
                    def key(*names):
                        qmp.call("send-key", {
                            "keys": [{"type": "qcode", "data": name} for name in names],
                            "hold-time": 100,
                        })
                        time.sleep(0.25)

                    def type_text(value):
                        for ch in value:
                            if ch.isupper():
                                key("shift", ch.lower())
                            else:
                                key({"/": "slash", ".": "dot", "\n": "ret"}.get(ch, ch))

                    key("ret")
                    type_text("root")
                    for name in ("tab", "spc", "ret"):
                        key(name)
                    wait(r"\[FSTAB\] automatic VirtIO mounted runtime=\d+ /mnt")
                    wait(r"\[TTY\]  Built-in shell ready")
                    wait(r"\[TTY-IPC\] shell cap lookup succeeded")
                    qmp.call("screendump", {"filename": str(out / "tty-ready.ppm")})
                    type_text("/mnt/MEDIA.ELF\n")
                    qmp.call("screendump", {"filename": str(out / "tty-probe.ppm")})
                    launched = wait(r"\[EXEC\] /mnt/MEDIA\.ELF fg pid=(\d+)")
                    wait(r"\[MEDIA-02\] PASS", 240)
                    wait(rf"process_mark_finished pid={launched[1]} [^\n]+ code=0")
                    report["cleanup"] = wait(r"\[MEDIA-02\] cleanup (.+)").group(1)
                    for expected in report["fixtures"]:
                        fields = wait(
                            rf"\[MEDIA-02\] file size={expected['size']} "
                            rf"seq={expected['seq']} tail={expected['tail']} back={expected['back']}"
                            r" cap=(\d+) peak=(\d+) reads=(\d+) seeks=(\d+) refills=(\d+)"
                            r" request=(\d+) allocations=(\d+) fd=(\d+)"
                        )
                        expected["guest"] = dict(zip(
                            ("capacity", "peak", "reads", "seeks", "refills", "request", "allocations", "fd"),
                            map(int, fields.groups()), strict=True,
                        ))
                    report["native_probe"] = "PASS"
                    key("ctrl", "f2")
                    qmp.call("screendump", {"filename": str(out / "desktop-login.ppm")})
                    type_text("root\n")
                    wait(r"\[VORTEX\] desktop layer registered, entering event loop")
                    wait(r"\[SESSION\] switched to F2 GraphicalDesktop")
                    wait(r"\[VORTEX\] wallpaper decode ok")
                    qmp.call("screendump", {"filename": str(out / "desktop.ppm")})
                    report["desktop"] = "PASS"
                finally:
                    qmp.stream.close()
                    qmp.socket.close()
                report["status"] = "PASS"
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
    parser.add_argument("iso", type=Path)
    parser.add_argument("probe", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    run(args.iso.resolve(), args.probe.resolve(), args.out.resolve())
