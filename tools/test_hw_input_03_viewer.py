#!/usr/bin/env python3
"""Verify frozen trace retrieval through the framebuffer using QMP and Tesseract."""

import argparse
from pathlib import Path
import subprocess
import time

from test_hw_input_01 import QmpPipe


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("mode", choices=("manual", "auto"))
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    work = args.out.resolve()
    work.mkdir(parents=True, exist_ok=True)
    serial = work / "serial.log"
    serial.write_text("")
    command = [
        "qemu-system-x86_64", "-machine", "q35", "-m", "1536", "-smp", "1",
        "-cdrom", str(args.iso.resolve()), "-boot", "d", "-display", "none",
        "-serial", f"file:{serial}" if args.mode == "manual" else "none",
        "-qmp", "stdio", "-no-reboot", "-device", "virtio-rng-pci,disable-modern=on",
        "-device", "qemu-xhci,id=hid,p2=2,p3=0",
        "-device", "usb-mouse,id=mouse,bus=hid.0,port=1",
    ]
    with (work / "qemu.log").open("w") as log, subprocess.Popen(
        command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log, bufsize=0
    ) as guest:
        try:
            qmp = QmpPipe(guest)

            def screenshot(name):
                path = work / f"{name}.ppm"
                qmp.call("screendump", {"filename": str(path)})
                result = subprocess.check_output(
                    ["tesseract", str(path), "stdout", "--psm", "6"],
                    stderr=subprocess.DEVNULL, text=True,
                )
                (work / f"{name}.txt").write_text(result)
                return result

            if args.mode == "manual":
                deadline = time.monotonic() + 90
                while time.monotonic() < deadline and guest.poll() is None:
                    records = serial.read_text(errors="replace")
                    if "[USB-MOUSE] boot mouse ready" in records and "Login screen ready" in records:
                        break
                    time.sleep(0.1)
                else:
                    raise RuntimeError(f"Boot readiness markers missing in {serial}")
                qmp.key("ctrl", "alt", "f8")
                assert "RECORDING" in screenshot("recording")
                qmp.key("esc")
                qmp.key("ctrl", "alt", "f9")
                qmp.key("ctrl", "alt", "f10")
                text = screenshot("frozen")
                assert "FROZEN" in text and "CAPTURE START" in text, text
                for index in range(1, 8):
                    if "OPERATOR MARK" in text and "CAPTURE FREEZE" in text:
                        break
                    qmp.key("pgdn")
                    text += screenshot(f"frozen-{index}")
                else:
                    raise RuntimeError("The frozen viewer did not display both markers")
                qmp.key("ctrl", "alt", "f11")
                assert "RECORDING" in screenshot("second-session")
            else:
                deadline = time.monotonic() + 100
                while time.monotonic() < deadline and guest.poll() is None:
                    text = screenshot("automatic")
                    if "FROZEN" in text and "Input diagnostics" in text:
                        break
                    time.sleep(1)
                else:
                    raise RuntimeError("Automatic frozen viewer did not appear")
            print(f"PASS {args.mode} screen retrieval")
            qmp.call("quit")
        finally:
            if guest.poll() is None:
                guest.terminate()
                guest.wait(timeout=15)


if __name__ == "__main__":
    main()
