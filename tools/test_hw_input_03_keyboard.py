#!/usr/bin/env python3
"""Exercise USB Boot Keyboard login, lifecycle and mixed-source routing in QEMU."""

import argparse
import concurrent.futures
import json
from pathlib import Path
import subprocess
import shutil
import time

from test_hw_input_01 import QmpPipe
import test_partitioned_storage as fixtures


class UsbKeyboardQmp(QmpPipe):
    def key_edge(self, name, down):
        self.call("input-send-event", {"events": [{
            "type": "key", "data": {"down": down, "key": {"type": "qcode", "data": name}},
        }]})

    def key(self, *codes):
        # The PS/2-oriented helper holds each key beyond the native USB repeat
        # delay. These are taps, with enough time for interrupt-IN servicing.
        for code in codes:
            self.key_edge(code, True)
        time.sleep(0.07)
        for code in reversed(codes):
            self.key_edge(code, False)
        time.sleep(0.16)


def run(iso, output, cpus, scenario, storage):
    work = output / f"{cpus}cpu-{scenario}"
    work.mkdir(parents=True, exist_ok=True)
    serial = work / "serial.log"
    serial.write_text("")
    mouse = scenario in ("coexist", "shared")
    machine = "q35" if scenario == "mixed" else "q35,i8042=off"
    command = [
        "qemu-system-x86_64", "-machine", machine, "-m", "1536",
        "-smp", str(cpus), "-cdrom", str(iso), "-boot", "d", "-display", "none",
        "-serial", f"file:{serial}", "-qmp", "stdio", "-no-reboot",
        "-device", "virtio-rng-pci,disable-modern=on",
        "-device", f"qemu-xhci,id=hid,p2={3 if storage else 2},p3=0",
    ]
    if scenario != "hotplug":
        command += ["-device", "usb-kbd,id=keyboard,bus=hid.0,port=1"]
    if mouse:
        command += ["-device", "usb-mouse,id=mouse,bus=hid.0,port=2"]
    if storage:
        image = work / "storage.img"
        shutil.copyfile(storage, image)
        command += [
            "-drive", f"id=fixture,file={image},if=none,format=raw",
            "-device", "usb-storage,id=disk,bus=hid.0,port=3,drive=fixture",
        ]
    (work / "command.json").write_text(json.dumps(command, indent=2) + "\n")

    with (work / "qemu.log").open("w") as log, subprocess.Popen(
        command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log, bufsize=0
    ) as guest:
        def records():
            return serial.read_text(errors="replace")

        def wait(marker, start=0, timeout=90):
            deadline = time.monotonic() + timeout
            while guest.poll() is None and time.monotonic() < deadline:
                trace = records()
                if "panicked at" in trace or "[FAULT]" in trace:
                    break
                if marker in trace[start:]:
                    return
                time.sleep(0.1)
            raise RuntimeError(f"{marker!r} missing in {serial}")

        def attach():
            start = len(records())
            qmp.call("device_add", {
                "driver": "usb-kbd", "id": "keyboard", "bus": "hid.0", "port": "1",
            })
            wait("[USB-HID] keyboard input route ready", start)

        def ps2_control(down):
            # The emulated i8042 places this Set 1 byte on its keyboard
            # output port and raises its normal interrupt. QMP keys use USB.
            for command in ["o /b 0x64 0xd2", f"o /b 0x60 {0x1d if down else 0x9d:#x}"]:
                reply = qmp.call("human-monitor-command", {"command-line": command})
                if reply.strip():
                    raise RuntimeError(f"i8042 output injection failed: {reply}")
            time.sleep(0.15)

        try:
            qmp = UsbKeyboardQmp(guest)
            wait("[TTY]  Login screen ready")
            if scenario == "hotplug":
                attach()
            else:
                wait("[USB-HID] keyboard input route ready")
            if mouse:
                wait("[USB-MOUSE] boot mouse ready")
            topology = {
                "usb": qmp.call("human-monitor-command", {"command-line": "info usb"}),
                "qtree": qmp.call("human-monitor-command", {"command-line": "info qtree"}),
            }
            (work / "topology.json").write_text(json.dumps(topology, indent=2) + "\n")

            wait("[SESSION-CONFIG] SERVICE_READY PASS")
            if scenario == "tty":
                qmp.key("ctrl", "f1")
                qmp.key("ret")
            else:
                qmp.key("ret")
                qmp.type("root\n")
                wait("[SESSION] switched to F2 GraphicalDesktop")
                wait("Vortex Shell phase=window_visible_on_screen")
                if scenario == "desktop":
                    wait("[VORTEX] wallpaper decode ok")
                    start = len(records())
                    qmp.key("ctrl", "spc")
                    wait("Run phase=window_visible_on_screen", start)
                    start = len(records())
                    for char in "sunlight-terminal":
                        qmp.type(char)
                        time.sleep(0.3)
                    qmp.call("screendump", {"filename": str(work / "runner-input.ppm")})
                    qmp.key("ret")
                    wait("[TERM] focus gained", start)
                    qmp.type("echo hw03-keyboard")
                    qmp.key("ret")
                    deadline = time.monotonic() + 15
                    shot = work / "terminal.ppm"
                    while time.monotonic() < deadline:
                        qmp.call("screendump", {"filename": str(shot)})
                        screen = subprocess.check_output(
                            ["tesseract", str(shot), "stdout", "--psm", "6"],
                            text=True, stderr=subprocess.DEVNULL,
                        )
                        (work / "terminal.txt").write_text(screen)
                        if any(line.strip() == "hw03-keyboard" for line in screen.splitlines()):
                            break
                        time.sleep(0.25)
                    else:
                        raise RuntimeError(f"Native terminal output missing in {shot}")
                if mouse:
                    start = len(records())
                    qmp.call("input-send-event", {"events": [
                        {"type": "rel", "data": {"axis": "x", "value": 15}},
                    ]})
                    wait("buttons=0x0 emit_dx=15", start)
                    # Give the compositor an independent neutral snapshot
                    # after desktop activation before deliberately pressing.
                    time.sleep(0.25)
                    qmp.call("input-send-event", {"events": [
                        {"type": "btn", "data": {"down": True, "button": "left"}},
                    ]})
                    wait("BUTTON_DOWN=0x1", start)
                    qmp.call("input-send-event", {"events": [
                        {"type": "btn", "data": {"down": False, "button": "left"}},
                    ]})
                    wait("BUTTON_UP=0x1", start)
                # Remove the active source while Ctrl is physically held, then
                # bind a new connection. An ordinary F1 must not switch VTs.
                qmp.key_edge("ctrl", True)
                time.sleep(0.25)
                if scenario == "mixed":
                    ps2_control(True)
                start = len(records())
                qmp.call("device_del", {"id": "keyboard"})
                wait("[USB-HID] boot keyboard detached", start)
                attach()
                start = len(records())
                qmp.key("f1")
                if scenario == "mixed":
                    wait("[SESSION] switched to F1 TTY/Login", start)
                    ps2_control(False)
                    start = len(records())
                    qmp.key("f2")
                    if "[SESSION] switched to F2 GraphicalDesktop" in records()[start:]:
                        raise RuntimeError(f"Stale PS/2 Ctrl after release in {serial}")
                else:
                    if "[SESSION] switched to F1 TTY/Login" in records()[start:]:
                        raise RuntimeError(f"Stale Ctrl after USB keyboard removal in {serial}")
                    qmp.key("ctrl", "f1")
                    wait("[SESSION] switched to F1 TTY/Login", start)
                start = len(records())
                qmp.key("ctrl", "f2")
                wait("[SESSION] switched to F2 GraphicalDesktop", start)
                start = len(records())
                qmp.key("ctrl", "f1")
                wait("[SESSION] switched to F1 TTY/Login", start)

            qmp.type("root")
            qmp.key("tab")
            qmp.key("spc")
            qmp.key("ret")
            wait("[TTY]  Built-in shell ready")
            qmp.type("shutdown")
            try:
                qmp.key_edge("ret", True)
            except (OSError, json.JSONDecodeError):
                pass
            if guest.wait(timeout=45) != 0 or "[ACPI] Writing S5 " not in records():
                raise RuntimeError(f"Native shutdown failed in {serial}")
            if storage:
                if "[USB-MSC] registered USB-backed disk" in records():
                    raise RuntimeError(f"Unexpected storage registration in {serial}")
                print(f"BLOCKED {cpus} vCPU shared USB keyboard, mouse and storage", flush=True)
            print(f"PASS {cpus} vCPU USB keyboard {scenario}", flush=True)
        finally:
            if guest.poll() is None:
                guest.terminate()
                guest.wait(timeout=15)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("--out", type=Path, default=Path("target/hw-input-03-keyboard-matrix"))
    parser.add_argument("--cpus", type=int, nargs="+", default=[1, 2, 4])
    parser.add_argument("--scenario", nargs="+", choices=("cold", "hotplug", "tty", "coexist", "shared", "mixed", "desktop"),
                        default=["cold", "hotplug", "tty", "coexist"])
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    storage = None
    if "shared" in args.scenario:
        fixtures.OUT = args.out.resolve()
        _, storage, _, _ = next(fixtures.fixtures())
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
        cases = {
            pool.submit(run, args.iso.resolve(), args.out.resolve(), cpu, scenario,
                        storage if scenario == "shared" else None): (cpu, scenario)
            for cpu in args.cpus for scenario in args.scenario
        }
        failed = False
        for result in concurrent.futures.as_completed(cases):
            try:
                result.result()
            except Exception as error:
                failed = True
                print(f"FAIL {cases[result]} {error}", flush=True)
    raise SystemExit(failed)


if __name__ == "__main__":
    main()
