#!/usr/bin/env python3
"""Validate host and native MEDIA-03B pixels, lifecycle, and timing."""

import argparse
import hashlib
import json
import math
import re
import statistics
import subprocess
import time
from pathlib import Path

from PIL import Image

from voice_recorder_qmp import Qmp

def screen_match(path, host_pixels, index):
    target = Image.frombytes("RGB", (320, 240), (host_pixels / f"MAIN-{index}.bgra").read_bytes(),
                             "raw", "BGRX")
    with Image.open(path) as image:
        screen = image.convert("RGB")
    raw = screen.tobytes()
    stride = screen.width * 3
    inset = 12
    interior = target.crop((inset, inset, 320 - inset, 240 - inset)).tobytes()
    anchor = target.crop((inset, 24, 320 - inset, 25)).tobytes()
    offset = raw.find(anchor)
    while offset != -1:
        row, column = divmod(offset, stride)
        x, y = column // 3 - inset, row - 24
        if (column % 3 == 0 and 0 <= x <= screen.width - 320
                and 0 <= y <= screen.height - 240):
            region = screen.crop((x + inset, y + inset, x + 320 - inset, y + 240 - inset))
            if region.tobytes() == interior:
                return dict(frame=[x, y, 320, 240], inset=inset,
                            matched_pixels=(320 - 2 * inset) * (240 - 2 * inset))
        offset = raw.find(anchor, offset + 1)
    raise RuntimeError("No exact interior pixel match in screenshot")


def run(options):
    out = options.out.resolve()
    out.mkdir(parents=True)
    report = {"status": "FAIL", "decode": "NOT_RUN", "visual": "NOT_RUN"}
    try:
        root = options.host_pixels
        for label in ("BOOT", "MEDIA"):
            subprocess.run(["mkfs.fat", "-F", "32", "-n", label, "-C", out / f"{label}.raw",
                            "65536"], check=True)
        for fixture in [*root.glob("*.AVI"), options.probe]:
            name = "VIDEO.ELF" if fixture == options.probe else fixture.name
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
                    if failure := re.search(r"\[MEDIA-03B\] FAIL[^\n]*", data):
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
                    wait(r"\[MEDIA-03B\] display 0 ", 240)
                    expected = (root / "host.txt").read_text().splitlines()[:-1]
                    for mode in ("buffer", "direct", "memory"):
                        rows = re.findall(rf"\[MEDIA-03B\] {mode} ((?:meta|frame) [^\n]+)", read())
                        reference = [line for line in expected if mode == "buffer" or " MAIN " in line]
                        assert len(rows) == len(reference)
                        for name in {line.split()[1] for line in reference}:
                            assert [line for line in rows if line.split()[1] == name] == [
                                line for line in reference if line.split()[1] == name], (mode, name)
                    report["decode"] = "PASS"
                    report["visual"] = "FAIL"
                    report["shots"] = {}
                    wait(r"\[MEDIA-03B\] faults PASS")
                    for index in range(121):
                        frame = index if index < 120 else 0
                        if index:
                            button = "home" if not frame else ("spc" if index % 2 else "right")
                            qmp.call("send-key", {"keys": [{"type": "qcode", "data": button}],
                                                  "hold-time": 30})
                            if frame:
                                wait(rf"\[MEDIA-03B\] display {frame} ", 10)
                            time.sleep(0.05)
                        if index not in (0, 59, 119, 120):
                            continue
                        shot = out / f"step-{index}.png"
                        deadline = time.monotonic() + 6
                        while True:
                            qmp.call("screendump", {"filename": str(shot), "format": "png"})
                            try:
                                region = screen_match(shot, root, frame)
                                break
                            except RuntimeError:
                                if time.monotonic() > deadline:
                                    raise
                                time.sleep(0.2)
                        report["shots"][shot.name] = dict(index=frame, region=region,
                            sha256=hashlib.sha256(shot.read_bytes()).hexdigest())
                    key("q")
                    wait(r"\[MEDIA-03B\] cleanup visual")
                    wait(rf"process_mark_finished pid={pid}\b [^\n]+ code=0")
                    report["visual"] = "PASS"
                    report["resources"] = re.findall(r"\[MEDIA-03B\] cleanup ([^\n]+)", read())
                    report["io"] = re.findall(r"\[MEDIA-03B\] stats ([^\n]+)", read())
                    rates = [int(ticks) / (1000 * int(ms)) for ms, ticks
                             in re.findall(r"\[MEDIA-03B\] clock (\d+) (\d+)", read())]
                    report["mhz"] = rates
                    assert len(rates) == 3 and min(rates) > 0
                    report["stable"] = max(rates) / min(rates) < 1.03
                    report["timing_us"] = {}

                    def summarize(group, labels, rows):
                        timing = {}
                        for label, values in zip(labels.split(), zip(*rows), strict=True):
                            samples = sorted(int(value) / statistics.median(rates) for value in values)
                            timing[label] = [len(samples), *[round(number, 3) for number in (
                                samples[0], statistics.median(samples),
                                samples[math.ceil(0.95 * len(samples)) - 1], samples[-1])]]
                        report["timing_us"][group] = timing

                    for mode in ("buffer", "direct", "memory"):
                        rows = [row.split() for row in re.findall(
                            rf"\[MEDIA-03B\] sample {mode} MAIN ([0-9 ]+)", read())]
                        assert len(rows) == 120
                        report[mode + "_decode_allocations"] = sorted(set(int(row.pop()) for row in rows))
                        summarize(mode, "read traversal packet inspect decode publish total", rows)
                    display = re.findall(r"\[MEDIA-03B\] display (\d+) (\d+) (\d+)", read())
                    assert [int(row[0]) for row in display] == [*range(120), 0]
                    summarize("window", "shm commit", [row[1:] for row in display])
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
    run(parser.parse_args())
