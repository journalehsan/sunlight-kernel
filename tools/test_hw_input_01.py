#!/usr/bin/env python3
"""Exercise the diagnostic ISO through native QEMU USB and PS/2 input devices."""

import argparse
from collections import Counter
import concurrent.futures
import hashlib
import json
from pathlib import Path
import re
import select
import shutil
import subprocess
import time

import test_partitioned_storage as fixtures
from voice_recorder_qmp import Qmp


class QmpPipe(Qmp):
    """Use QEMU's standard I/O monitor, with serial on its own log file."""

    def __init__(self, process):
        self.process = process
        self.stream = self
        json.loads(self.readline())
        self.call("qmp_capabilities")

    def write(self, data):
        self.process.stdin.write(data)

    def readline(self):
        if not select.select([self.process.stdout], [], [], 10)[0]:
            raise TimeoutError("QMP response deadline")
        return self.process.stdout.readline()


def run(iso, out, cpus, topology, image, check_idle, machine, read_only_storage=False,
        ovmf=None, ovmf_vars=None):
    work = out / f"{cpus}cpu-{topology}"
    work.mkdir(parents=True, exist_ok=True)
    serial = work / "serial.log"
    serial.write_text("")
    has_mouse = topology not in ("storage", "ordinary")
    shared = topology.startswith("shared-")
    has_storage = topology in ("storage", "combined") or shared
    boot_mouse = topology in ("mouse-cold", "combined", "shared-cold", "shared-storage-hotplug")
    boot_storage = has_storage and topology != "shared-storage-hotplug"
    args = [
        "qemu-system-x86_64", "-machine", machine,
        "-cdrom", str(iso), "-boot", "d", "-m", "1536",
        "-smp", str(cpus), "-display", "none", "-serial", f"file:{serial}",
        "-device", "virtio-rng-pci,disable-modern=on",
        "-qmp", "stdio", "-no-reboot",
    ]
    if ovmf:
        variables = work / "OVMF_VARS.fd"
        shutil.copyfile(ovmf_vars, variables)
        args += ["-drive", f"if=pflash,format=raw,unit=0,readonly=on,file={ovmf}",
                 "-drive", f"if=pflash,format=raw,unit=1,file={variables}"]
    if has_mouse:
        args += ["-device", "qemu-xhci,id=hid" + (",p2=2,p3=0" if shared else "")]
        if boot_mouse:
            args += ["-device", "usb-mouse,bus=hid.0,port=2,id=mouse"]
    if has_storage:
        local_image = work / "storage.img"
        shutil.copyfile(image, local_image)
        if read_only_storage:
            before = hashlib.sha256(local_image.read_bytes()).hexdigest()
            trace = work / "commands.trace"
            events = work / "trace-events"
            events.write_text("usb_xhci_reset\nscsi_disk_new_request\n")
            args += ["-trace", f"events={events},file={trace}"]
        args += [
            *([] if shared else ["-device", "qemu-xhci,id=storage,p2=1,p3=0"]),
            "-drive", f"id=fixture,file={local_image},if=none,format=raw"
            + (",readonly=on" if read_only_storage else ""),
        ]
        if boot_storage:
            args += ["-device", f"usb-storage,bus={'hid' if shared else 'storage'}.0,port=1,drive=fixture"]
    (work / "command.json").write_text(json.dumps(args, indent=2) + "\n")
    with (work / "qemu.log").open("w") as log, subprocess.Popen(
        args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log, bufsize=0
    ) as guest:
        def read():
            return serial.read_text(errors="replace")

        def wait(pattern, start=0, timeout=90):
            deadline = time.monotonic() + timeout
            while time.monotonic() < deadline and guest.poll() is None:
                records = read()
                if "panicked at" in records or "[FAULT]" in records:
                    raise RuntimeError(f"Guest fault in {serial}")
                match = re.search(pattern, records[start:])
                if match:
                    return match
                time.sleep(.15)
            if guest.poll() is not None:
                raise RuntimeError(f"QEMU exited early while waiting for {pattern!r}. See {work / 'qemu.log'}")
            raise RuntimeError(f"Timed out on {pattern!r} in {serial}")

        def attach_idle(device_id):
            start = len(read())
            qmp.call("device_add", {"driver": "usb-mouse", "id": device_id,
                                    "bus": "hid.0", "port": "2"})
            wait(r"\[USB-MOUSE\] boot mouse ready", start)
            if not check_idle:
                return
            time.sleep(1)
            records = read()[start:]
            if not re.search(r"\[USB-HW-INPUT\][^\n]* bound ", records):
                raise RuntimeError(f"USB pointer diagnostics must be enabled for {serial}")
            if re.search(
                r"\[COMPOSITOR\][^\n]*BUTTON_DOWN=0x[1-9a-f]"
                r"|\[USB-HW-INPUT\][^\n]* route [^\n]* down=0x[1-9a-f]",
                records,
            ):
                raise RuntimeError(f"Idle USB attachment published a button down in {serial}")
            print(f"{cpus} vCPU {topology} idle attach produced no button down", flush=True)

        try:
            wait(r"\[TTY\]  Login screen ready")
            if boot_storage and topology != "shared-cold":
                wait(r"\[USB-MSC\] registered USB-backed disk")
            qmp = QmpPipe(guest)
            if shared:
                if topology == "shared-mouse-hotplug":
                    wait(r"\[USB-MOUSE\] no usable xHCI boot mouse")
                    qmp.call("device_add", {"driver": "usb-mouse", "id": "mouse",
                                            "bus": "hid.0", "port": "2"})
                elif topology == "shared-storage-hotplug":
                    wait(r"\[USB-MOUSE\] boot mouse ready")
                    qmp.call("device_add", {"driver": "usb-storage", "id": "disk",
                                            "bus": "hid.0", "port": "1", "drive": "fixture"})
                else:
                    wait(r"\[USB-MSC\] controller profile rejected")
                    wait(r"\[USB-MOUSE\] boot mouse ready")
                topology_dump = {
                    "usb": qmp.call("human-monitor-command", {"command-line": "info usb"}),
                    "qtree": qmp.call("human-monitor-command", {"command-line": "info qtree"}),
                    "pci": qmp.call("query-pci"),
                }
                (work / "topology.json").write_text(json.dumps(topology_dump, indent=2) + "\n")
                boot_mouse = has_mouse = False
            if boot_mouse:
                wait(r"\[USB-MOUSE\] boot mouse ready")
            if topology == "mouse-login":
                attach_idle("mouse")
            time.sleep(3)
            qmp.key("ret")
            qmp.type("root\n")
            wait(r"\[SESSION\] switched to F2 GraphicalDesktop")
            print(f"{cpus} vCPU {topology} desktop ready", flush=True)

            if has_mouse:
                wait(r"Vortex Shell phase=window_visible_on_screen")
                if topology == "mouse":
                    attach_idle("mouse")

                def input_event(kind, **data):
                    qmp.call("input-send-event", {"events": [{"type": kind, "data": data}]})

                def choose_mouse(name):
                    devices = qmp.call("query-mice")
                    for mouse in devices:
                        if mouse["name"] == name:
                            qmp.call("human-monitor-command", {
                                "command-line": f"mouse_set {mouse['index']}",
                            })
                            return
                    raise RuntimeError(f"{name} missing from QEMU mouse list {devices!r}")

                def edge(button, down, mask):
                    start = len(read())
                    input_event("btn", button=button, down=down)
                    pattern = "BUTTON_DOWN" if down else "BUTTON_UP"
                    wait(rf"\[COMPOSITOR\][^\n]*{pattern}={mask}\b", start, timeout=12)

                choose_mouse("QEMU HID Mouse")
                input_event("rel", axis="x", value=15)
                time.sleep(1)
                for button, mask in [("left", "0x1"), ("right", "0x2"), ("middle", "0x4"), ("left", "0x1")]:
                    edge(button, True, mask)
                    edge(button, False, mask)

                # Interleave two hardware sources while the USB mouse holds left.
                edge("left", True, "0x1")
                input_event("rel", axis="x", value=35)
                time.sleep(.25)
                choose_mouse("QEMU PS/2 Mouse")
                edge("right", True, "0x2")
                edge("right", False, "0x2")
                start = len(read())
                qmp.call("device_del", {"id": "mouse"})
                wait(r"\[USB-MOUSE\] boot mouse detached", start)
                wait(r"\[COMPOSITOR\][^\n]*BUTTON_UP=0x1\b", start)
                attach_idle("mouse2")
                choose_mouse("QEMU HID Mouse")
                edge("left", True, "0x1")
                edge("left", False, "0x1")
                print(f"{cpus} vCPU {topology} USB edges and hotplug passed", flush=True)

            qmp.key("ctrl", "f1")
            wait(r"\[SESSION\] switched to F1 TTY/Login")
            qmp.type("root")
            qmp.key("tab")
            qmp.key("spc")
            qmp.key("ret")
            wait(r"\[TTY\]  Built-in shell ready")
            qmp.type("shutdown")
            try:
                qmp.call("input-send-event", {"events": [{
                    "type": "key", "data": {"down": True, "key": {"type": "qcode", "data": "ret"}},
                }]})
            except (OSError, json.JSONDecodeError):
                # ACPI S5 can close QMP before the command reply arrives.
                pass
            if guest.wait(timeout=45) != 0:
                raise RuntimeError(f"Guest shutdown failed in {serial}")
            if "[ACPI] Writing S5 " not in read():
                raise RuntimeError(f"No native shutdown marker in {serial}")
            if shared:
                storage_bound = "[USB-MSC] registered USB-backed disk" in read()
                mouse_bound = "[USB-MOUSE] boot mouse ready" in read()
                expected = (True, False) if topology == "shared-mouse-hotplug" else (False, True)
                if (storage_bound, mouse_bound) != expected:
                    raise RuntimeError(f"Unexpected binding on shared controller in {serial}")
                print(f"BLOCKED {cpus} vCPU {topology} "
                      f"storage_bound={storage_bound} mouse_bound={mouse_bound}", flush=True)
            if boot_storage and topology != "shared-cold":
                settlement = ("read-only, writable service admission disabled" if read_only_storage
                              else "[VFS-SHUTDOWN] settlement confirmed before ACPI S5")
                if settlement not in read():
                    raise RuntimeError(f"No storage admission/settlement marker in {serial}")
            if has_storage and read_only_storage:
                trace_text = trace.read_text()
                firmware_trace, reset, incumbent_trace = trace_text.rpartition("usb_xhci_reset")
                guest_probe = re.search(
                    r"scsi_disk_new_request Command: lun=0 tag=0x1 data=12 ", incumbent_trace
                )
                if not reset or not guest_probe:
                    raise RuntimeError(f"Cannot identify the incumbent controller probe in {trace}")
                pattern = r"scsi_disk_new_request .*?data=([0-9a-f]{2})"
                firmware = re.findall(pattern, firmware_trace)
                cdbs = re.findall(pattern, incumbent_trace)
                after = hashlib.sha256(local_image.read_bytes()).hexdigest()
                (work / "hashes.json").write_text(json.dumps(dict(
                    before=before, after=after, firmware_cdbs=dict(Counter(firmware)),
                    incumbent_cdbs=dict(Counter(cdbs)))))
                if before != after or "28" not in cdbs or set(cdbs) - {"00", "03", "12", "1a", "25", "28"}:
                    raise RuntimeError(f"Unexpected USB storage evidence in {trace}")
            print(f"PASS {cpus} vCPU {topology} orderly shutdown", flush=True)
        finally:
            if guest.poll() is None:
                guest.terminate()
                guest.wait(timeout=15)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("--out", type=Path, default=Path("target/hw-input-01-native"))
    parser.add_argument("--cpus", type=int, nargs="+", default=[1, 2, 4])
    parser.add_argument("--machine", default="pc")
    parser.add_argument("--topology", choices=("ordinary", "mouse", "mouse-cold", "mouse-login", "storage", "combined", "shared-cold",
                                              "shared-mouse-hotplug", "shared-storage-hotplug"),
                        nargs="+", default=["mouse", "storage", "combined"])
    parser.add_argument("--check-idle", action="store_true",
                        help="require HW-INPUT-02 traces and check idle attachment")
    parser.add_argument("--read-only-storage", action="store_true",
                        help="use a read-only QEMU fixture and audit its SCSI commands")
    parser.add_argument("--ovmf", type=Path)
    parser.add_argument("--ovmf-vars", type=Path)
    args = parser.parse_args()
    if bool(args.ovmf) != bool(args.ovmf_vars):
        parser.error("--ovmf and --ovmf-vars must be supplied together")
    args.out.mkdir(parents=True, exist_ok=True)
    fixtures.OUT = args.out.resolve()
    image = None
    if any(topology in ("storage", "combined") or topology.startswith("shared-")
           for topology in args.topology):
        _, image, _, _ = next(fixtures.fixtures())
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
        cases = [(cpus, topology, pool.submit(run, args.iso.resolve(), fixtures.OUT, cpus, topology,
                  image, args.check_idle, args.machine, args.read_only_storage, args.ovmf, args.ovmf_vars))
                 for cpus in args.cpus for topology in args.topology]
        failed = False
        for cpus, topology, result in cases:
            try:
                result.result()
            except Exception as error:
                failed = True
                print(f"FAIL {cpus} vCPU {topology} {error}", flush=True)
    raise SystemExit(failed)


if __name__ == "__main__":
    main()
