#!/usr/bin/env python3
"""Validate host and native MEDIA-03A pixels, lifecycle, and timing."""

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

FIXTURES = Path(__file__).resolve().parents[1] / "sunlight-media/tests/fixtures/jpeg"


def fnv(data):
    result = 0xCBF29CE484222325
    for byte in data:
        result = ((result ^ byte) * 0x100000001B3) & ((1 << 64) - 1)
    return f"{result:016x}"


def pixel_reference(host_pixels):
    results = {}
    for file, record in json.loads((FIXTURES / "manifest.json").read_text())["fixtures"].items():
        name = Path(file).stem
        fixture = FIXTURES / file
        assert hashlib.sha256(fixture.read_bytes()).hexdigest() == record["sha256"]
        decoded = (host_pixels / f"{name}.bgra").read_bytes()
        width, height = record["dimensions"]
        assert len(decoded) == width * height * 4 and set(decoded[3::4]) == {255}
        actual = Image.frombytes("RGB", (width, height), decoded, "raw", "BGRX")
        with Image.open(fixture) as reference:
            expected = reference.convert("RGB")
        errors = sorted(abs(actual - expected) for actual, expected in zip(
            actual.tobytes(), expected.tobytes(), strict=True))
        p95 = errors[math.ceil(0.95 * len(errors)) - 1]
        mean = statistics.mean(errors)
        assert mean <= 3 and p95 <= 8 and errors[-1] <= 100, (name, mean, p95, errors[-1])
        coords = [(width // 8, height // 8), (width * 5 // 8, height // 8),
                  (width // 8, height * 7 // 8)]
        samples = [(xy, actual.getpixel(xy), expected.getpixel(xy)) for xy in coords]
        if name == "BARS":
            top, blue, bottom = [sample[1] for sample in samples]
            assert top[0] > 190 and blue[2] > 190 and top[0] - bottom[0] > 60
        results[name] = dict(width=width, height=height, stride=width * 4,
                             compressed=record["bytes"], payload=len(decoded), fnv=fnv(decoded),
                             mae=mean, p95=p95, max=errors[-1], samples=samples)
    return results


def screen_match(path, host_pixels):
    target = Image.frombytes("RGB", (320, 240), (host_pixels / "BARS.bgra").read_bytes(),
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
        report["pixels"] = pixel_reference(options.host_pixels)
        for label in ("BOOT", "MEDIA"):
            subprocess.run(["mkfs.fat", "-F", "32", "-n", label, "-C", out / f"{label}.raw",
                            "65536"], check=True)
        for fixture in [*FIXTURES.glob("*.JPG"), options.probe]:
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
                    if failure := re.search(r"\[MEDIA-03A\] FAIL[^\n]*", data):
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
                    wait(r"\[MEDIA-03A\] decode PASS", 150)
                    for name, item in report["pixels"].items():
                        wait(rf"\[MEDIA-03A\] pixels {name} {item['width']} {item['height']} "
                             rf"{item['compressed']} {item['payload']} {item['fnv']}\b", 3)
                    report["decode"] = "PASS"
                    report["cleanup"] = wait(r"\[MEDIA-03A\] cleanup ([^\n]+)")[1]
                    rates = [int(ticks) / (1000 * int(ms)) for ms, ticks
                             in re.findall(r"\[MEDIA-03A\] clock (\d+) (\d+)", read())]
                    report["tsc_mhz_calibrations"] = rates
                    report["clock_status"] = (
                        "calibrated" if len(rates) == 3 and min(rates) > 0
                        and max(rates) / min(rates) < 1.03 else "unstable"
                    )
                    timing = {}
                    phases = ("file", "preflight", "allocation", "codec", "total_decode", "release", "allocs")
                    for name in ("BARS", "PHOTO"):
                        rows = [[int(tick) for tick in row.split()] for row in re.findall(
                            rf"\[MEDIA-03A\] sample {name} ([0-9 ]+)", read())]
                        assert len(rows) == 60
                        timing[name] = {}
                        for phase, values in zip(phases, zip(*rows), strict=True):
                            if phase == "allocs":
                                timing[name][phase] = sorted(set(values))
                                continue
                            median = statistics.median(rates)
                            samples = sorted(value / median for value in values)
                            timing[name][phase] = dict(n=len(samples), min_us=samples[0],
                                                       median_us=statistics.median(samples),
                                                       p95_us=samples[math.ceil(0.95 * len(samples)) - 1],
                                                       max_us=samples[-1])
                    report["timing"] = timing
                    report["visual"] = "FAIL"
                    wait(r"\[MEDIA-03A\] visual committed", 10)
                    shot = out / "jpeg-window.png"
                    deadline = time.monotonic() + 5
                    while True:
                        qmp.call("screendump", {"filename": str(shot), "format": "png"})
                        try:
                            report["visual_region"] = screen_match(shot, options.host_pixels)
                            break
                        except RuntimeError:
                            if time.monotonic() > deadline:
                                raise
                            time.sleep(0.2)
                    qmp.call("send-key", {
                        "keys": [{"type": "qcode", "data": "q"}],
                        "hold-time": 60,
                    })
                    wait(r"\[MEDIA-03A\] visual closed", 10)
                    wait(r"\[MEDIA-03A\] visual cleanup")
                    wait(rf"process_mark_finished pid={pid}\b [^\n]+ code=0")
                    report["visual"] = "PASS"
                    report["screenshot"] = str(shot)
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
