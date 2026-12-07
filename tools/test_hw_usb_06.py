#!/usr/bin/env python3
"""Qualify direct Ring 3 xHCI and USB Mass Storage on one Q35 controller."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import re
import time

from test_hw_input_03_keyboard import UsbKeyboardQmp


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


class RuntimeKeyboardQmp(UsbKeyboardQmp):
    def key(self, *codes):
        # The diagnostic commands run through the same emulated Boot Keyboard
        # as login. Leave room for guest scheduling under host TCG contention.
        for code in codes:
            self.key_edge(code, True)
        time.sleep(0.13)
        for code in reversed(codes):
            self.key_edge(code, False)
        time.sleep(0.19)


def run(iso, work, cpus, firmware, stress, fault_timeout, audit=False, runtime=False, lifecycle=False, takeover=False, owner_exit=False):
    work.mkdir(parents=True, exist_ok=True)
    media = work / "fixture.img"
    with media.open("wb") as stream:
        stream.write(bytes((i * 29 + i // 512 * 17) & 255 for i in range(4096)))
        stream.truncate(4 * 1024 * 1024)
    before = digest(media)
    serial = work / "serial.log"
    serial.write_text("")
    read_limit = "x-bps-read=128" if fault_timeout else "x-iops-read=4"
    command = [
        "qemu-system-x86_64", "-machine", "q35,i8042=off", "-smp", str(cpus),
        "-m", "1536", "-cdrom", str(iso), "-boot", "d", "-display", "none",
        "-serial", f"file:{serial}", "-qmp", "stdio", "-no-reboot",
        "-device", "virtio-rng-pci,disable-modern=on",
        "-device", "qemu-xhci,id=usb,addr=04.0,p2=3,p3=0",
        "-device", "usb-mouse,id=pointer,bus=usb.0,port=1",
        "-device", "usb-kbd,id=keyboard,bus=usb.0,port=2",
        "-blockdev", f"driver=file,node-name=fixture-file,filename={media},read-only=on",
        "-blockdev", "driver=raw,node-name=fixture-raw,file=fixture-file,read-only=on",
        "-object", f"throttle-group,id=storage-reads,{read_limit}",
        "-blockdev", "driver=throttle,node-name=fixture,file=fixture-raw,throttle-group=storage-reads,read-only=on",
        "-device", "usb-storage,id=disk,bus=usb.0,port=3,drive=fixture",
    ]
    if owner_exit:
        # Keep PS/2 keyboard access after terminating the USB controller owner.
        command[2] = "q35"
        index = command.index("usb-kbd,id=keyboard,bus=usb.0,port=2")
        del command[index - 1:index + 1]
    if audit:
        command.remove("-no-reboot")
    if firmware is not None:
        command.extend(["-bios", str(firmware)])
    (work / "command.json").write_text(json.dumps(command, indent=2) + "\n")

    def records():
        return serial.read_text(errors="replace")

    def wait(marker, start=0, timeout=30, interval=0.1):
        deadline = time.monotonic() + timeout
        while guest.poll() is None and time.monotonic() < deadline:
            trace = records()
            markers = (marker,) if isinstance(marker, str) else marker
            if any(value in trace[start:] for value in markers):
                return trace
            if "[FAULT]" in trace or (not audit and "[USB-DIRECT] denied PCI" in trace):
                break
            time.sleep(interval)
        raise RuntimeError(f"{marker!r} missing in {serial}")

    def hotplug(device, driver, port, removed, attached, **kwargs):
        start = len(records())
        qmp.call("device_del", {"id": device})
        wait(removed, start)
        qmp.call("device_add", {
            "driver": driver, "id": device, "bus": "usb.0", "port": str(port), **kwargs,
        })
        return wait(attached, start)

    try:
        with (work / "qemu.log").open("w") as log, subprocess.Popen(
            command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log, bufsize=0
        ) as guest:
            try:
                qmp = RuntimeKeyboardQmp(guest) if runtime else UsbKeyboardQmp(guest)
                if audit:
                    decision = ("[USB-DIRECT] reserved PCI", "[USB-DIRECT] denied PCI")
                    cold = wait(decision, timeout=90)
                    (work / "pci-cold.json").write_text(json.dumps(qmp.call("query-pci"), indent=2))
                    qmp.call("system_reset")
                    wait(decision, len(cold), timeout=90)
                    (work / "pci-warm.json").write_text(json.dumps(qmp.call("query-pci"), indent=2))
                    return
                initial = wait("[USB-DIRECT] claim PCI 00:04.0", timeout=90)
                if takeover:
                    phases = ("[USB-FW] exclusive preparation PCI 00:04.0 q35-tcg",
                              "[USB-FW] preparation settled HCH=1 CNR=0 BME=0 rings=clear irq=masked",
                              "[USB-DIRECT] reserved PCI 00:04.0",
                              "[USB-DIRECT] claim PCI 00:04.0")
                    positions = [initial.find(phase) for phase in phases]
                    if any(pos < 0 for pos in positions) or positions != sorted(set(positions)):
                        raise RuntimeError(f"Firmware was not settled before grant in {serial}")
                if owner_exit:
                    owner = re.search(r"\[USB-DIRECT\] claim PCI 00:04.0 pid=(\d+)", initial)[1]
                    wait("blocks=8192 block_size=512")
                    wait("[TTY]  Login screen ready")
                    wait("[SESSION-CONFIG] SERVICE_READY PASS")
                    qmp.key("ret")
                    qmp.type("root\n")
                    wait("[SESSION] switched to F2 GraphicalDesktop")
                    qmp.key("ctrl", "f1")
                    wait("[SESSION] switched to F1 TTY/Login")
                    qmp.type("root")
                    qmp.key("tab")
                    qmp.key("spc")
                    qmp.key("ret")
                    wait("[TTY-IPC] shell cap lookup succeeded")
                    start = len(records())
                    qmp.type("sunlightctl usb list\n")
                    wait("[TTY]  exit: sunlightctl usb list -> 0", start)
                    qmp.type(f"kill -9 {owner}\n")
                    wait(f"process_reaped pid={owner} name='sunlight-usb-mouse'", start)
                    start = len(records())
                    qmp.type("sunlightctl usb list\n")
                    wait("error=authenticated USB storage endpoint unavailable", start)
                    wait("[TTY]  exit: sunlightctl usb list -> 1", start)
                    qmp.type("shutdown")
                    try:
                        qmp.key_edge("ret", True)
                    except (OSError, EOFError, json.JSONDecodeError):
                        if "[ACPI] Writing S5 " not in records():
                            raise
                    if guest.wait(timeout=45) != 0 or "[ACPI] Writing S5 " not in records():
                        raise RuntimeError(f"Native shutdown missing in {serial}")
                    assert records().count("[USB-DIRECT] claim PCI") == 1
                    assert records().count("[USB-DIRECT] DMA generation=1") == 1
                    return
                wait("[USB-MOUSE] boot mouse ready")
                wait("[USB-HID] keyboard input route ready")
                wait("blocks=8192 block_size=512")
                if fault_timeout and not runtime:
                    wait("blocks=1 bytes=512 fnv1a64=70fefb7cf41b6d25 fixture=true")
                    wait("error=Timeout")
                    wait("boot mouse detached")
                    wait("boot keyboard detached")
                    time.sleep(5)
                    assert "faulted=true" in records()
                    assert "fnv1a64=339f9cbf8622f125" not in records()
                    assert records().count("[USB-DIRECT] DMA generation=1") == 1
                    return
                if runtime:
                    trace = wait("[USB-BLK] runtime endpoint ready")
                else:
                    trace = wait("blocks=2 bytes=1024 fnv1a64=339f9cbf8622f125 fixture=true")
                    assert "blocks=1 bytes=512 fnv1a64=70fefb7cf41b6d25 fixture=true" in trace
                assert "[USB-MSC] probing PCI 0:4:0" not in trace
                assert "[USB-MSC] registered USB-backed disk" not in trace
                topology = {
                    "usb": qmp.call("human-monitor-command", {"command-line": "info usb"}),
                    "qtree": qmp.call("human-monitor-command", {"command-line": "info qtree"}),
                    "pci": qmp.call("query-pci"),
                }
                (work / "topology.json").write_text(json.dumps(topology, indent=2) + "\n")
                assert topology["qtree"].count('dev: qemu-xhci, id "usb"') == 1
                for port, identity in ((1, "pointer"), (2, "keyboard"), (3, "disk")):
                    assert any(f"Port {port}," in line and line.endswith(f"ID: {identity}")
                               for line in topology["usb"].splitlines())
                wait("[TTY]  Login screen ready")
                wait("[SESSION-CONFIG] SERVICE_READY PASS")
                qmp.key("ret")
                qmp.type("root\n")
                wait("[SESSION] switched to F2 GraphicalDesktop")
                wait("Vortex Shell phase=window_visible_on_screen")
                start = len(records())
                qmp.call("input-send-event", {"events": [
                    {"type": "rel", "data": {"axis": "x", "value": 15}},
                ]})
                wait("buttons=0x0 emit_dx=15", start)
                for down, marker in ((True, "BUTTON_DOWN=0x1"), (False, "BUTTON_UP=0x1")):
                    qmp.call("input-send-event", {"events": [
                        {"type": "btn", "data": {"down": down, "button": "left"}},
                    ]})
                    wait(marker, start)
                hotplug("pointer", "usb-mouse", 1, "boot mouse detached", "boot mouse ready")
                hotplug("keyboard", "usb-kbd", 2, "boot keyboard detached", "keyboard input route ready")
                disk = {"driver": "usb-storage", "id": "disk", "bus": "usb.0",
                        "port": "3", "drive": "fixture"}
                if not stress and not runtime:
                    # Limit the real block backend's IOPS so input and disconnect can
                    # arrive during a pending, hardware-backed read TD.
                    start = len(records())
                    qmp.call("device_del", {"id": "disk"})
                    wait("[USB-MSC-R3] removed", start)
                    qmp.call("device_add", disk)
                    wait("bytes=1024", start, interval=0.01)
                    qmp.call("input-send-event", {"events": [
                        {"type": "rel", "data": {"axis": "x", "value": 21}},
                    ]})
                    wait("hid-completion-during-bulk", start)
                    wait("blocks=2 bytes=1024 fnv1a64=339f9cbf8622f125 fixture=true", start)
                    wait("emit_dx=21", start)

                    start = len(records())
                    qmp.call("device_del", {"id": "disk"})
                    wait("[USB-MSC-R3] removed", start)
                    qmp.call("device_add", disk)
                    wait("bytes=1024", start, interval=0.01)
                    qmp.call("device_del", {"id": "disk"})
                    wait("[USB-MSC-R3] cancelled", start)
                    wait("error=Offline", start)
                    start = len(records())
                    qmp.call("device_add", disk)
                    wait("blocks=2 bytes=1024 fnv1a64=339f9cbf8622f125 fixture=true", start)
                if stress and not runtime:
                    start = len(records())
                    qmp.call("device_del", {"id": "disk"})
                    wait("[USB-MSC-R3] removed", start)
                    completed = cancelled = 0
                    attempts = 0
                    while completed + cancelled < stress:
                        attempts += 1
                        if attempts > stress * 2:
                            raise RuntimeError(f"Too many missed cancellation windows in {serial}")
                        start = len(records())
                        qmp.call("device_add", disk)
                        if cancelled < completed:
                            wait("bytes=1024", start, interval=0.005)
                            qmp.call("device_del", {"id": "disk"})
                            trace = wait(("error=Offline", "[USB-MSC-R3] removed"), start)[start:]
                            if "[USB-MSC-R3] cancelled" in trace:
                                cancelled += 1
                            time.sleep(0.15)
                        else:
                            wait("blocks=2 bytes=1024 fnv1a64=339f9cbf8622f125 fixture=true", start)
                            qmp.call("device_del", {"id": "disk"})
                            wait("[USB-MSC-R3] removed", start)
                            completed += 1
                    (work / "stress.json").write_text(json.dumps({
                        "completed": completed, "cancelled": cancelled, "attempts": attempts,
                    }) + "\n")
                start = len(records())
                qmp.key("ctrl", "f1")
                wait("[SESSION] switched to F1 TTY/Login", start)
                qmp.type("root")
                qmp.key("tab")
                qmp.key("spc")
                qmp.key("ret")
                wait("[TTY]  Built-in shell ready")
                if runtime:
                    wait("[TTY-IPC] shell cap lookup succeeded")

                    def client(args, marker, timeout=30):
                        start = len(records())
                        qmp.type(f"sunlightctl usb {args}\n")
                        wait(marker, start, timeout=timeout)
                        trace = wait(f"[TTY]  exit: sunlightctl usb {args} ->", start, timeout=15)
                        time.sleep(0.35)
                        return trace[start:]

                    if fault_timeout:
                        client("stress 3 0 2 3", "status=Timeout")
                        wait("boot mouse detached")
                        trace = wait("boot keyboard detached")
                        timeout_pos = trace.index("status=Timeout")
                        time.sleep(5)
                        assert not re.search(r"^\[USB-BLK-CLIENT\].*status=OK$", records()[timeout_pos:], re.M)
                        assert records().count("[USB-DIRECT] DMA generation=1") == 1
                        return
                    client("list", "blocks=8192 block_size=512")
                    client("read 3 0 1", "fnv1a64=70fefb7cf41b6d25 status=OK")
                    client("read 3 0 2", "fnv1a64=339f9cbf8622f125 status=OK")
                    client("read 3 8192 1", "error=Invalid")
                    client("read 3 0 9", "error=Invalid")
                    if stress:
                        # Both ranges are selected at runtime by separate native invocations.
                        for lba, count, runs in ((0, 1, stress // 2), (1, 2, stress - stress // 2)):
                            if not runs:
                                continue
                            start = len(records())
                            qmp.type(f"sunlightctl usb stress 3 {lba} {count} {runs}\n")
                            marker = f"completed={runs}" if runs > 1 else f"lba={lba} blocks={count} requested="
                            wait(marker, start, timeout=max(30, runs * 3))
                            trace = wait(f"[TTY]  exit: sunlightctl usb stress 3 {lba} {count} {runs} -> 0", start)[start:]
                            hashes = re.findall(r"^\[USB-BLK-CLIENT\].*fnv1a64=([0-9a-f]{16}) status=OK$", trace, re.M)
                            with media.open("rb") as stream:
                                stream.seek(lba * 512)
                                expected = 0xcbf29ce484222325
                                for byte in stream.read(count * 512):
                                    expected = ((expected ^ byte) * 0x100000001b3) & ((1 << 64) - 1)
                            if hashes != [f"{expected:016x}"] * runs:
                                raise RuntimeError(f"Incorrect runtime fixture payload in {serial}")
                    if lifecycle:
                        client("probe 3", "unauthorized=1")
                        client("abandon 3", "client exited during request; result discarded")
                        start = len(records())
                        qmp.type("sunlightctl usb watch 3\n")
                        wait("watching grant=", start)
                        qmp.call("device_del", {"id": "disk"})
                        wait("[USB-MSC-R3] removed", start)
                        qmp.call("device_add", disk)
                        wait("old grant rejected after reconnect", start)
                        wait("[TTY]  exit: sunlightctl usb watch 3 -> 0", start)
                        time.sleep(0.35)
                    client("cancel 3 0 2", "status=Cancelled")

                    start = len(records())
                    qmp.type("sunlightctl usb stress 3 1 2 8")
                    qmp.key("ret")
                    first = "lba=1 blocks=2 requested=1024 returned=1024"
                    completed = wait(first, start, interval=0.005)
                    wait("bytes=1024", completed.index(first, start) + len(first), interval=0.005)
                    deadline = time.monotonic() + 2
                    hid_slots = set()
                    while time.monotonic() < deadline and hid_slots != {"1", "2"}:
                        qmp.call("input-send-event", {"events": [
                            {"type": "rel", "data": {"axis": "x", "value": 21}},
                        ]})
                        qmp.key_edge("shift", True)
                        time.sleep(0.03)
                        qmp.key_edge("shift", False)
                        hid_slots.update(re.findall(
                            r"hid-completion-during-bulk hid_slot=([12])",
                            records()[start:],
                        ))
                    if hid_slots != {"1", "2"}:
                        raise RuntimeError(f"Missing mouse or keyboard overlap: {hid_slots} in {serial}")
                    wait("completed=8", start)
                    wait("[TTY]  exit: sunlightctl usb stress 3 1 2 8 -> 0", start)

                    start = len(records())
                    qmp.type("sunlightctl usb stress 3 1 2 4")
                    qmp.key("ret")
                    first = "lba=1 blocks=2 requested=1024 returned=1024"
                    completed = wait(first, start, interval=0.005)
                    wait("bytes=1024", completed.index(first, start) + len(first), interval=0.005)
                    qmp.call("device_del", {"id": "disk"})
                    wait("status=Offline", start)
                    wait("[TTY]  exit: sunlightctl usb stress 3 1 2 4 ->", start)
                    wait("[USB-MSC-R3] removed", start)
                    start = len(records())
                    qmp.call("device_add", disk)
                    wait("blocks=8192 block_size=512", start)
                    client("read 3 0 2", "fnv1a64=339f9cbf8622f125 status=OK")
                    if lifecycle:
                        client("parallel 3 1", "parallel clients completed", timeout=60)

                qmp.type("shutdown")
                try:
                    qmp.key_edge("ret", True)
                except (OSError, EOFError, json.JSONDecodeError):
                    if "[ACPI] Writing S5 " not in records():
                        raise
                if guest.wait(timeout=45) != 0 or "[ACPI] Writing S5 " not in records():
                    raise RuntimeError(f"Native shutdown missing in {serial}")
            finally:
                if guest.poll() is None:
                    guest.terminate()
                    guest.wait(timeout=15)
    finally:
        after = digest(media)
        (work / "media-hashes.json").write_text(json.dumps({"before": before, "after": after}) + "\n")
        if after != before:
            raise RuntimeError(f"Fixture changed in {work}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cpus", nargs="+", type=int, default=[1, 2, 4], choices=[1, 2, 4])
    parser.add_argument("--firmware", type=Path)
    modes = parser.add_mutually_exclusive_group()
    parser.add_argument("--runtime", action="store_true")
    parser.add_argument("--lifecycle", action="store_true")
    parser.add_argument("--takeover", action="store_true", help="require settled firmware preparation before the grant")
    modes.add_argument("--audit", action="store_true")
    modes.add_argument("--owner-exit", action="store_true")
    modes.add_argument("--stress", type=int, default=0)
    modes.add_argument("--timeout", action="store_true", help="hold the second read past its deadline")
    args = parser.parse_args()
    if (args.lifecycle or args.owner_exit) and not args.runtime:
        parser.error("--lifecycle and --owner-exit require --runtime")
    if args.stress < 0:
        parser.error("--stress must be nonnegative")
    failures = []
    for cpus in args.cpus:
        try:
            run(args.iso.resolve(), args.output.resolve() / f"{cpus}cpu", cpus, args.firmware, args.stress, args.timeout, args.audit, args.runtime, args.lifecycle, args.takeover, args.owner_exit)
            case = "native read deadline and controller quarantine" if args.timeout else "direct USB fixture"
            if args.runtime:
                case = "native USB runtime client"
            if args.owner_exit:
                case = "USB runtime owner exit and endpoint retirement"
            if args.audit:
                case = "cold and warm firmware snapshots"
            print(f"PASS {cpus} vCPU {case}", flush=True)
        except (RuntimeError, OSError, subprocess.TimeoutExpired) as error:
            print(f"FAIL {cpus} vCPU {error}", flush=True)
            failures.append(cpus)
    if failures:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
