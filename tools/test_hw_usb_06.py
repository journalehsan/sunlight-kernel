#!/usr/bin/env python3
"""Qualify direct Ring 3 xHCI and USB Mass Storage on one Q35 controller."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import re
import sys
import time
import tempfile

from test_hw_input_03_keyboard import UsbKeyboardQmp
from usb_hid_latency import measure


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


class BreakpointQmp(RuntimeKeyboardQmp):
    def readline(self):
        while True:
            line = super().readline()
            if line.strip() == b"blkdebug: Suspended request 'usb09a'":
                self.held = True
            elif line.strip() == b"blkdebug: Resuming request 'usb09a'":
                self.held = False
            else:
                return line

    def backend(self, command):
        response = self.call("human-monitor-command", {
            "command-line": f'qemu-io fixture-gate "{command} usb09a"',
        })
        if response.strip():
            raise RuntimeError(f"backend {command}: {response}")


def run(iso, work, cpus, firmware, stress, fault_timeout, audit=False, runtime=False, lifecycle=False, takeover=False, owner_exit=False, publication=False, retained=False, held_remove=False, authority=False, issuer_loss=False, active=None, repeats=1, future=False, wrap=None, short=False, write=None, reboot_image=None):
    work.mkdir(parents=True, exist_ok=not (active or future))
    overlap = write in {"write-overlap", "flush-overlap"}
    flush_timeout = write in {"flush-uncertain", "flush-overlap"}
    media_error = write == "media-error"
    gated_mutation = write in {"uncertain", "write-overlap"} or flush_timeout or media_error
    reconnect = write == "reconnect"
    flush = write in {"flush", "flush-matrix", "reconnect"} or flush_timeout
    multi = write in {"matrix", "flush-matrix"}
    media = work / "fixture.img"
    if reboot_image:
        media.hardlink_to(reboot_image)
    else:
        with media.open("xb" if future else "wb") as stream:
            stream.write(bytes((i * 29 + i // 512 * 17) & 255 for i in range(4096)))
            stream.truncate(4 * 1024 * 1024)
    before = digest(media)
    serial = work / "serial.log"
    serial.write_text("")
    read_limit = "x-bps-read=128" if fault_timeout else "x-iops-read=200" if (wrap or short) else "x-iops-read=4"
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
    if future:
        import secrets
        import struct
        record = [1, 127 if flush else 63, secrets.randbelow(2**63-1)+1, 0x20, 3, 0x000146f4,
                  8192, 512, 2, 4, 1024, 1, 3, 8, secrets.randbelow(2**64-1)+1]
        if reconnect:
            record[-2] = 6
        provision = work / "host-record"
        provision.write_bytes(struct.pack("<15Q", *record))
        command += ["-fw_cfg", f"name=opt/sunlight/block-fixture,file={provision}"]
        start = command.index("-blockdev")
        del command[start:command.index("-device", start)]
        hashes = {}
        for name in ("fixture", "other", "protected"):
            path = work / (name + ".img")
            if name != "fixture":
                with path.open("xb") as stream:
                    stream.write(name.encode())
                    stream.truncate(4*1024*1024)
            hashes[name] = digest(path)
            nodes = ["-blockdev", f"driver=file,node-name={name}-base,filename={path},read-only=on"]
            if name == "protected":
                nodes += ["-blockdev", f"driver=raw,node-name={name},file={name}-base,read-only=on"]
            else:
                overlay = work / (name+".qcow2")
                backing = ["-F", "raw", "-b", str(path)] if write else []
                subprocess.run(["qemu-img","create","-q","-f","qcow2", *backing, str(overlay),"4M"],check=True)
                nodes += ["-blockdev", f"driver=file,node-name={name}-overlay,filename={overlay},cache.direct=off,cache.no-flush=off",
                          "-blockdev", f"driver=qcow2,node-name={name},file={name}-overlay,backing={name}-base"]
            command[start:start] = nodes
        command += ["-trace", f"enable=scsi_disk_new_request,file={work / 'commands.trace'}"]
        if gated_mutation:
            from usb_read_gate import ReadGate
            write_socket = tempfile.TemporaryDirectory(prefix="usb10b-")
            gated_media = media
            if overlap or media_error:
                gated_media = work / "gated.img"
                gated_media.write_bytes(media.read_bytes())
            write_gate = ReadGate(gated_media, Path(write_socket.name) / "nbd", work / "write-gate.jsonl",
                                  write_payload=None if flush_timeout else bytes([0xa5]) * 512,
                                  hold_flush=flush_timeout, succeed=overlap, modify_then_fail=media_error)
            command += ["-blockdev", "driver=nbd,node-name=fixture-gate,export=,"
                         f"server.type=unix,server.path={write_gate.path}"]
        (work/"provision.json").write_text(json.dumps(dict(record=record, fixtures=hashes,
            attachments=["3:fixture","6:other","7:protected","8:fixture"]),indent=2))
    if audit:
        command.remove("-no-reboot")
    if firmware is not None:
        command.extend(["-bios", str(firmware)])
    if held_remove:
        raw = command.index("driver=raw,node-name=fixture-raw,file=fixture-file,read-only=on")
        command[raw:raw+1] = ["driver=blkdebug,node-name=fixture-gate,image=fixture-file,read-only=on",
                               "-blockdev", "driver=raw,node-name=fixture-raw,file=fixture-gate,read-only=on"]
        command[:0] = ["stdbuf", "-oL"]
        command += ["-trace", "enable=usb_xhci_xfer_*,file=" + str(work / "xhci.trace")]
    if active:
        from usb_read_gate import ReadGate
        temporary = tempfile.TemporaryDirectory(prefix="usb09c-")
        path = Path(temporary.name) / "nbd"
        gate = ReadGate(media, path, work / "events.jsonl")
        index = command.index("-blockdev")
        command[index:command.index("-device", index)] = [
            "-blockdev", f"driver=nbd,node-name=fixture,server.type=unix,server.path={path},read-only=on",
        ]
        events = work / "trace-events"
        events.write_text("usb_xhci_fetch_trb\nusb_xhci_xfer_*\nusb_xhci_ep_stop\nusb_xhci_slot_disable\nusb_msd_*\nscsi_disk_new_request\nusb_port_detach\nscsi_req_cancel\nqmp_enter_device_del\nqmp_exit_device_del\n")
        command += ["-trace", f"events={events},file={work / 'xhci.trace'}"]
    if wrap or short:
        events = work / "trace-events"
        events.write_text("usb_xhci_fetch_trb\nusb_xhci_xfer_*\nusb_xhci_ep_*\nusb_msd_*\nscsi_disk_new_request\n")
        command += ["-trace", f"events={events},file={work / 'xhci.trace'}"]
    if future or active or wrap or short:
        index = command.index("usb-storage,id=disk,bus=usb.0,port=3,drive=fixture")
        del command[index-1:index+1]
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
                qmp = BreakpointQmp(guest) if held_remove else RuntimeKeyboardQmp(guest) if runtime else UsbKeyboardQmp(guest)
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
                if future or active or wrap or short:
                    wait("[USB-BLK] runtime endpoint ready")
                    qmp.call("device_add", {"driver":"usb-storage","id":"disk","bus":"usb.0",
                                             "port":"3","drive":"fixture-gate" if gated_mutation else "fixture",**({"serial":f"{record[-1]:016x}"} if future else {})})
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
                if authority:
                    wait("[BLOCK-PROBE] verified 512 fixture bytes")
                    wait("[BLOCK-PROBE] range/write/flush/revoke PASS")
                    wait("[BLOCK-PROBE] issuance denied")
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
                if future:
                    disk["serial"] = f"{record[-1]:016x}"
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
                    if write or reboot_image:
                        ready = wait("[TTY]  sunshell registered as 'sshl'")
                        if "[TTY-IPC] shell cap lookup succeeded" not in ready:
                            qmp.key("shift")
                    wait("[TTY-IPC] shell cap lookup succeeded")

                    def client(args, marker, timeout=30):
                        start = len(records())
                        qmp.type(f"sunlightctl usb {args}\n")
                        wait(marker, start, timeout=timeout)
                        trace = wait(f"[TTY]  exit: sunlightctl usb {args} ->", start, timeout=15)
                        time.sleep(0.35)
                        return trace[start:]

                    if reboot_image:
                        client(f"verify 3 1 5 {fnv(media.read_bytes()[512:3072])}", "status=OK")
                    if reconnect:
                        mark = len(records())
                        qmp.type("sunlightctl usb reconnect\n")
                        wait("reconnect ready controller=", mark)
                        qmp.call("device_del", {"id": "disk"})
                        wait("[USB-MSC-R3] removed", mark)
                        qmp.call("device_add", dict(disk, drive="other"))
                        wait("reconnect PASS connection=", mark)
                        wait("[TTY]  exit: sunlightctl usb reconnect -> 0", mark)
                    elif write:
                        original = media.read_bytes()
                        start, end = 1024, 1536
                        expected = original[:start] + bytes([0xa5]) * 512 + original[end:]
                        verify = lambda lba, data: client(
                            f"verify 3 {lba} {len(data)//512} {fnv(data)}", "status=OK")
                        verify(1, original[512:3072] if multi else original[512:2048])
                        if gated_mutation:
                            args = "flush 3" if flush_timeout else "write 3 request-scoped 2 1 fill:a5"
                            qmp.type(f"sunlightctl usb {args}")
                            write_gate.arm.set()
                            mark = len(records())
                            qmp.key_edge("ret", True)
                            if not write_gate.held.wait(8):
                                raise RuntimeError("mutation backend suspension not witnessed")
                            (work / "mutation-suspended").touch()
                            if media_error:
                                write_gate.release.set()
                                wait("completed=0 sense=0x0b0006 possibly_submitted=1 outcome=10 (SCSI)", mark, timeout=15)
                                wait("outcome=10 dma_settled=true", mark)
                                qmp.key_edge("ret", False)
                                return
                            if overlap:
                                qmp.key_edge("ret", False)
                                def mouse(event, marker):
                                    pos = len(records())
                                    qmp.call("input-send-event", {"events": [event]})
                                    trace = wait(marker, pos, timeout=1, interval=0.001)
                                    write_gate.note("mouse", evidence=next(line for line in trace[pos:].splitlines() if marker in line))

                                mouse({"type": "rel", "data": {"axis": "x", "value": 23}}, "dx=23 dy=0 ack=true")
                                for down in (True, False):
                                    mouse({"type": "btn", "data": {"button": "left", "down": down}},
                                          f"buttons={int(down)} dx=0 dy=0 ack=true")
                                    pos = len(records())
                                    qmp.key_edge("shift", down)
                                    trace = wait(" keyboard=", pos, timeout=1, interval=0.001)
                                    write_gate.note("keyboard", evidence=next(line for line in trace[pos:].splitlines() if " keyboard=" in line))
                                if "possibly_submitted=1 outcome=" in records()[mark:] or write_gate.release.is_set():
                                    raise RuntimeError("mutation terminated before input was acknowledged")
                                write_gate.release.set()
                                wait("possibly_submitted=1 outcome=0 (OK)", mark, timeout=15)
                                wait(f"[TTY]  exit: sunlightctl usb {args} -> 0", mark)
                                return
                            wait("possibly_submitted=1 outcome=17", mark, timeout=15)
                            wait("dma_settled=false", mark)
                            write_gate.note("client-indeterminate")
                            write_gate.release.set()
                            qmp.key_edge("ret", False)
                            return
                        client("write 3 request-scoped 2 1 fill:a5", "possibly_submitted=1 outcome=0 (OK)")
                        if multi:
                            client("write 3 request-scoped 3 2 fill:5a", "possibly_submitted=1 outcome=0 (OK)")
                        if flush:
                            client("flush 3", "possibly_submitted=1 outcome=0 (OK)")
                        if multi:
                            verify(1, expected[512:1536] + bytes([0x5a]) * 1024 + original[2560:3072])
                        else:
                            verify(1, expected[512:2048])
                        mark = len(records())
                        qmp.call("input-send-event", {"events": [
                            {"type": "rel", "data": {"axis": "x", "value": 23}},
                        ]})
                        wait("emit_dx=23", mark)
                        for name, failure in (("other", "Denied"), ("protected", "ReadOnly")):
                            mark = len(records())
                            qmp.call("device_del", {"id": "disk"})
                            wait("[USB-MSC-R3] removed", mark)
                            qmp.call("device_add", dict(disk, drive=name, serial="0000000000000000"))
                            wait("[USB-MEDIUM] connection=", mark)
                            client("write 3 request-scoped 2 1 fill:a5", f"error={failure}")
                            if flush:
                                client("flush 3", f"error={failure}")
                    if write or reboot_image:
                        qmp.type("shutdown")
                        try:
                            qmp.key_edge("ret", True)
                        except (OSError, EOFError, json.JSONDecodeError):
                            if "[ACPI] Writing S5 " not in records():
                                raise
                        if guest.wait(timeout=45) != 0 or "[ACPI] Writing S5 " not in records():
                            raise RuntimeError("missing native shutdown")
                        (work / "s5.json").write_text(json.dumps({"exit": guest.returncode}))
                        return

                    if authority:
                        if future:
                            client("future allow", "future allow PASS")
                            start = len(records())
                            qmp.type("sunlightctl usb future detach\n")
                            wait("for detach",start)
                            for name, test in [("other","denied"),("protected","protected"),("fixture","allow")]:
                                mark = len(records())
                                qmp.call("device_del", {"id":"disk"})
                                wait("[USB-MSC-R3] removed",mark)
                                if name == "other":
                                    wait("future detach PASS",start)
                                qmp.call("device_add", dict(disk,drive=name,serial=disk["serial"] if name=="fixture" else "0000000000000000"))
                                wait("[USB-MEDIUM] connection=",mark)
                                client(f"future {test}", f"future {test} PASS")
                            if issuer_loss:
                                client("future restart","future restart PASS")
                        trace = client("isolate 3", "foreign grant rejected Stale")
                        grant = re.search(r"exit with grant=(\d+)", trace)[1]
                        client(f"reuse {grant}", "foreign grant rejected Stale")
                    if retained or authority:
                        start = len(records())
                        qmp.type("sunlightctl usb retain 3\n")
                        ready = wait("ready for detach", start)
                        request = re.search(r"retained request=(\d+) grant=\d+ ready for detach", ready[start:])
                        if request is None:
                            raise RuntimeError("missing retained request identity")
                        qmp.call("device_del", {"id": "disk"})
                        wait(f"retired request={request[1]} ready for reconnect", start)
                        qmp.call("device_add", disk)
                        trace = wait("[TTY]  exit: sunlightctl usb retain 3 ->", start)[start:]
                        if ("[TTY]  exit: sunlightctl usb retain 3 -> 0" not in trace
                                or len(re.findall(rf"\[USB-BLK\] terminal request={request[1]} ", trace)) != 1):
                            raise RuntimeError("retained request regression")
                        if authority:
                            if issuer_loss:
                                start = len(records())
                                qmp.type("sunlightctl stop sunlight-sm\n")
                                wait("Stopped sunlight-sm.service", start)
                                trace = client("read 3 0 1", "error=Denied")
                                if "status=OK" in trace:
                                    raise RuntimeError("read accepted with the authority stopped")
                                start = len(records())
                                qmp.type("sunlightctl start sunlight-sm\n")
                                wait("[SM] Registered as 'sm'", start)
                                client("verify 3 0 1 70fefb7cf41b6d25", "fnv1a64=70fefb7cf41b6d25 status=OK")
                            qmp.type("shutdown")
                            try:
                                qmp.key_edge("ret", True)
                            except (OSError, EOFError, json.JSONDecodeError):
                                if "[ACPI] Writing S5 " not in records():
                                    raise
                            if guest.wait(timeout=45) != 0 or "[ACPI] Writing S5 " not in records():
                                raise RuntimeError("missing native shutdown")
                        return

                    if wrap or short:
                        if short:
                            short_case(work, qmp, wait, records, client)
                        else:
                            wrap_case(wrap, work, qmp, wait, records, client)
                        if wrap not in (None, "default"):
                            return
                        qmp.type("shutdown")
                        try:
                            qmp.key_edge("ret", True)
                        except (OSError, EOFError, json.JSONDecodeError):
                            if "[ACPI] Writing S5 " not in records():
                                raise
                        if guest.wait(timeout=45) != 0 or "[ACPI] Writing S5 " not in records():
                            raise RuntimeError("missing native shutdown")
                        return
                    if active:
                        for iteration in range(repeats):
                            cases = {"pair": ("cancel", "remove"), "retirement-pair": ("cancel", "retirement"), "lifecycle": ("queued", "exit", "revoke", "issuer")}
                            for action in cases.get(active, (active,)):
                                gate.note("begin", iteration=iteration+1, action=action)
                                active_case(action, work, gate, qmp, wait, records, disk)
                                gate.note("pass", iteration=iteration+1, action=action)
                        return
                    if held_remove:
                        qmp.type("sunlightctl usb read 3 1 2")
                        qmp.backend("break read_aio")
                        start = len(records())
                        qmp.key_edge("ret", True)
                        wait("bulk-submit endpoint=", start, interval=0.005)
                        qmp.backend("wait_break")
                        if not getattr(qmp, "held", False):
                            raise RuntimeError("backend suspension not witnessed")
                        qmp.call("device_del", {"id": "disk"})
                        wait("cancelled generation=", start, interval=0.005)
                        qmp.backend("resume")
                        trace = wait("error=Offline", start)[start:]
                        if "bulk-complete" in trace or "status=Timeout" in trace:
                            raise RuntimeError("unexpected transfer completion or timeout")
                        qmp.key_edge("ret", False)
                        return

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
                    if publication:
                        info = client("info 3", "read_only=true flush_supported=false max_bytes=4096")
                        if not re.search(r"controller_generation=1 connection_generation=[1-9]\d* ", info):
                            raise RuntimeError("Missing authenticated device generation")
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
                    if publication:
                        result = measure(records()[start:].splitlines())
                        (work / "publication.json").write_text(json.dumps(result, indent=2) + "\n")
                        if {sample["kind"] for sample in result["samples"] if sample["during"]} != {"mouse", "keyboard"}:
                            raise RuntimeError("Missing acknowledged input during a pending storage data TD")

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
                    try:
                        guest.wait(timeout=15)
                    except subprocess.TimeoutExpired:
                        guest.kill()
                        guest.wait()
    finally:
        if gated_mutation:
            write_gate.close()
            write_socket.cleanup()
        if write and sys.exc_info()[1] is not None:
            (work / "guest-failure.txt").write_text(str(sys.exc_info()[1]) + "\n")
        if future:
            closed = {name:digest(work/(name+".img")) for name in hashes}
            (work/"fixture-hashes.json").write_text(json.dumps(dict(before=hashes,after=closed),indent=2))
            if closed != hashes:
                raise RuntimeError("fixture hash changed")
            for name in ("fixture","other"):
                if write and (name == "fixture" or reconnect):
                    continue
                extents = json.loads(subprocess.check_output(["qemu-img","map","--output=json",
                                      str(work/(name+".qcow2"))]))
                if not extents or any((extent["data"] or extent["present"])
                                      and (not write or extent["depth"] == 0) for extent in extents):
                    raise RuntimeError("guest allocated overlay sectors")
            trace = (work/"commands.trace").read_text()
            commands = [re.fullmatch(r"scsi_disk_new_request Command: .* data=([0-9a-f]{2})(?: [0-9a-f]{2})*\s*",line)
                        for line in trace.splitlines()]
            allowed = {"00","03","12","1a","25","28","5a","88","9e"}
            if write:
                allowed.add("2a")
            if flush:
                allowed.add("35")
            if not commands or any(not item or item[1] not in allowed for item in commands):
                raise RuntimeError("unexpected SCSI trace")
            if write:
                raw = gated_media if overlap or media_error else work / "resolved.img"
                if not (overlap or media_error):
                    subprocess.run(["qemu-img", "convert", "-O", "raw", str(work / "fixture.qcow2"), str(raw)], check=True)
                actual = raw.read_bytes()
                baseline = media.read_bytes()
                expected = baseline if flush_timeout else baseline[:1024] + bytes([0xa5]) * 512 + baseline[1536:]
                cdbs = [] if flush_timeout else ["2a 00 00 00 00 02 00 00 01 00"]
                if multi:
                    expected = expected[:1536] + bytes([0x5a]) * 1024 + expected[2560:]
                    cdbs.append("2a 00 00 00 00 03 00 00 02 00")
                if reconnect:
                    cdbs *= 2
                    replacement = work / "replacement-resolved.img"
                    subprocess.run(["qemu-img", "convert", "-O", "raw", str(work / "other.qcow2"), str(replacement)], check=True)
                    other = (work / "other.img").read_bytes()
                    if replacement.read_bytes() != other[:1024] + bytes([0x5a]) * 512 + other[1536:]:
                        raise RuntimeError("unexpected replacement image")
                writes = [item[0].strip() for item in commands if item[1] == "2a"]
                (work / "write-verification.json").write_text(json.dumps(dict(
                    writes=writes, offset=1024, length=0 if flush_timeout else 1536 if multi else 512, base_sha256=digest(media),
                    resolved_sha256=digest(raw), expected_sha256=hashlib.sha256(expected).hexdigest(),
                    region_sha256=hashlib.sha256(actual[1024:1024 if flush_timeout else 2560 if multi else 1536]).hexdigest(),
                    exact=actual == expected), indent=2))
                contents_ok = (actual == baseline if flush_timeout else
                               actual[:1024] == baseline[:1024] and actual[1536:] == baseline[1536:]
                               if write == "uncertain" else actual == expected)
                if not contents_ok or [line.split("data=")[1] for line in writes] != cdbs:
                    raise RuntimeError("unexpected WRITE(10) trace or resolved media contents")
                if flush:
                    mutations = [item[0].split("data=")[1].strip() for item in commands if item[1] in {"2a", "35"}]
                    barrier = ["35 00 00 00 00 00 00 00 00 00"]
                    if mutations != ((cdbs[:1] + barrier) * 2 if reconnect else cdbs + barrier):
                        raise RuntimeError(f"unexpected mutation ordering: {mutations}")
        if active:
            gate.close()
            temporary.cleanup()
        after = digest(media)
        (work / "media-hashes.json").write_text(json.dumps({"before": before, "after": after}) + "\n")
        if after != before:
            raise RuntimeError(f"Fixture changed in {work}")


def wrap_case(kind, work, qmp, wait, records, client):
    """Drive genuine reads until the live bulk-IN ring reuses a recorded TRB."""
    with (work / "fixture.img").open("rb") as stream:
        expected = 0xcbf29ce484222325
        for byte in stream.read(1536)[512:]:
            expected = ((expected ^ byte) * 0x100000001b3) & ((1 << 64) - 1)
    lba1 = f"{expected:016x}"
    start = len(records())
    client(f"verify 3 1 2 {lba1}", f"fnv1a64={lba1} status=OK")
    record = re.search(r"\[USB-09F\] record trb=(0x\w+) tag=(0x\w+) cycle=(\d) slot=(\d+) ep=(\d+) dma=(0x\w+) event=(0x\w+)/(0x\w+)/(0x\w+)", records()[start:])
    if not record:
        raise RuntimeError("no recorded genuine 1024-byte completion")
    batches = 0
    while "[USB-09F] reuse " not in records()[start:]:
        batches += 1
        if batches > 8:
            raise RuntimeError("recorded TRB address was not reused")
        mark = len(records())
        qmp.type(f"sunlightctl usb verify 3 1 2 {lba1}\n")
        wait("[TTY]  exit: sunlightctl usb verify 3 1 2", mark, timeout=30)
        if "[USB-09F] reuse " in records()[start:]:
            break
        time.sleep(0.35)
        mark = len(records())
        qmp.type("sunlightctl usb stress 3 1 2 20\n")
        trace = wait("[TTY]  exit: sunlightctl usb stress 3 1 2 20 ->", mark, timeout=60)[mark:]
        if "[USB-09F] reuse " in trace:
            break
        if "completed=20" not in trace:
            raise RuntimeError("wrap traffic failed before reuse")
        time.sleep(0.35)
    data = records()[start:]
    reuse = re.search(r"\[USB-09F\] reuse trb=(0x\w+) old_tag=(0x\w+) new_tag=(0x\w+) old_cycle=(\d) new_cycle=(\d) slot=(\d+) ep=(\d+) dma=(0x\w+) ring_reused=true", data)
    if not reuse or reuse[1] != record[1] or reuse[2] != record[2] or reuse[2] == reuse[3]:
        raise RuntimeError("reuse does not match the recorded TD")
    injected = re.findall(r"\[USB-09F\] injected n=(\d) trb=(0x\w+) tag=(0x\w+) event=(\S+) disposition=(\w+)", data)
    with (work / "xhci.trace").open() as stream:
        hardware = stream.read()
    fetches = re.findall(rf"usb_xhci_fetch_trb addr 0x0*{reuse[1][2:]}, TR_NORMAL, p (0x[0-9a-f]+), s 0x00000400", hardware)
    if len(fetches) < 2 or any(int(f, 16) != int(reuse[8], 16) for f in fetches):
        raise RuntimeError(f"controller did not fetch the reused TRB twice: {fetches}")
    reads = re.findall(r"\[USB-BLK-CLIENT\] id=\d+ lba=1 blocks=2 requested=1024 returned=1024 duration_ms=\d+ fnv1a64=([0-9a-f]{16}) status=OK", data)
    if kind == "default" and (not reads or set(reads) != {lba1}):
        raise RuntimeError("independent read integrity failed")
    outcome = dict(record=record.groups(), reuse=reuse.groups(), injected=injected, batches=batches,
                   hardware_fetches=len(fetches), verified_reads=len(reads))
    if kind == "default":
        if [d for *_, d in injected] != ["Ignore"] * 4:
            raise RuntimeError(f"stale events were not ignored: {injected}")
        genuine = re.findall(rf"\[USB-09F\] genuine trb={reuse[1]} tag={reuse[3]} event=(\S+) disposition=(Complete[^\n]*)", data)
        if len(genuine) != 1 or "length: 1024" not in genuine[0][1]:
            raise RuntimeError(f"replacement not completed exactly once: {genuine}")
        stall = wait("[USB-09F] stall-recovery result=", start, timeout=30)[start:]
        pointer = re.search(r"\[USB-09F\] pointer-error ep=(\d+) event_ptr=(0x\w+) cc=6 state=2 dequeue=(0x\w+) cycle=(\d) confirmed=true", stall)
        if (not pointer or "genuine-stall result=Err(Stall)" not in stall
                or "stall-recovery result=Ok(())" not in stall or "controller fenced" in stall):
            raise RuntimeError("genuine stall on reused address not recovered")
        outcome["stall"] = pointer.groups()
        time.sleep(0.5)
        client(f"verify 3 1 2 {lba1}", f"fnv1a64={lba1} status=OK")
        client("verify 3 0 1 70fefb7cf41b6d25", "fnv1a64=70fefb7cf41b6d25 status=OK")
        start = len(records())
        qmp.call("input-send-event", {"events": [{"type": "rel", "data": {"axis": "x", "value": 15}}]})
        wait("emit_dx=15", start, timeout=5)
        qmp.key_edge("shift", True)
        qmp.key_edge("shift", False)
        wait(" keyboard=", start, timeout=5)
    else:
        if len(injected) != 1 or injected[0][4] != "Fence":
            raise RuntimeError(f"ambiguous pointer event not fenced: {injected}")
        fenced = wait("ambiguous bulk completion after ring reuse; controller fenced", start, timeout=10)[start:]
        trace = wait("[TTY]  exit: sunlightctl usb", start, timeout=30)[start:]
        late = records()[start:]
        after = late[late.index("[USB-09F] reuse"):]
        if (re.search(rf"\[USB-09F\] genuine trb={reuse[1]} ", late)
                or re.search(r"^\[USB-BLK-CLIENT\] id=\d+ .*status=OK$", after, re.M)
                or not re.search(r"^\[USB-BLK-CLIENT\] id=\d+ lba=1 blocks=2 requested=1024 returned=0 .*status=Transport", after, re.M)):
            raise RuntimeError("ambiguous event produced a completion")
        outcome["terminal"] = re.search(r"^\[USB-BLK-CLIENT\] (id=\d+ .*status=Transport.*)$", after, re.M)[1]
        wait("boot keyboard detached", start, timeout=10)
        wait("boot mouse detached", start, timeout=10)
        time.sleep(1)
        with (work / "xhci.trace").open() as stream:
            tail = stream.read()[len(hardware):]
        if re.search(r"usb_xhci_fetch_trb addr \S+, TR_NORMAL", tail):
            raise RuntimeError("fenced controller fetched another transfer")
        outcome["hid_fenced"] = True
        time.sleep(2)
        if records().count("[USB-DIRECT] DMA generation=1") != 1:
            raise RuntimeError("fenced arena reallocated")
        outcome["fence"] = True
    (work / "wrap.json").write_text(json.dumps(outcome, indent=2) + "\n")


SHORT = re.compile(r"\[USB-10A\] short n=(\d+) requested=(\d+) actual=(\d+) cc=(\d+) ed=(\d) event=(\S+) tag=(0x\w+) slot=(\d+) ep=(\d+) trb=(0x\w+) cycle=(\d) ring_reused=(\w+) ep_state=(\d) dequeue=(0x\w+) dma=(0x\w+)")


def short_case(work, qmp, wait, records, client):
    """Genuine short packets on the live bulk-IN ring, before and after reuse."""
    with (work / "fixture.img").open("rb") as stream:
        image = stream.read(1536)
    def fnv(data):
        value = 0xcbf29ce484222325
        for byte in data:
            value = ((value ^ byte) * 0x100000001b3) & ((1 << 64) - 1)
        return f"{value:016x}"
    lba1, lba0 = fnv(image[512:1536]), fnv(image[:512])
    start = len(records())
    client(f"verify 3 1 2 {lba1}", f"fnv1a64={lba1} status=OK")
    batches = 0
    while not any(m[11] == "true" for m in SHORT.findall(records()[start:])):
        batches += 1
        if batches > 6:
            raise RuntimeError("bulk-IN ring did not wrap")
        client("stress 3 1 2 20", "completed=20")
    client(f"verify 3 1 2 {lba1}", f"fnv1a64={lba1} status=OK")
    client(f"verify 3 0 1 {lba0}", f"fnv1a64={lba0} status=OK")
    data = records()[start:]
    events = SHORT.findall(records())
    fresh = [e for e in events if e[11] == "false"]
    reused = [e for e in events if e[11] == "true"]
    if not all(any(e[1] == size for e in group) for group in (fresh, reused) for size in ("512", "1536")):
        raise RuntimeError("missing short packets before or after wrap")
    for e in events:
        requested, actual, cc, ed = int(e[1]), int(e[2]), int(e[3]), int(e[4])
        if cc != 13 or ed != 1 or actual >= requested or (requested, actual) not in ((512, 13), (1536, 1024)):
            raise RuntimeError(f"unexpected short event {e}")
    with (work / "xhci.trace").open() as stream:
        hardware = stream.read()
    reused_trbs = sorted({e[9] for e in reused} & {e[9] for e in fresh})
    reads = re.findall(r"\[USB-BLK-CLIENT\] id=\d+ lba=1 blocks=2 requested=1024 returned=1024 duration_ms=\d+ fnv1a64=([0-9a-f]{16}) status=OK", data)
    if not reads or set(reads) != {lba1}:
        raise RuntimeError("short-packet read integrity failed")
    if "controller fenced" in data or "status=Transport" in data or "[USB-10A] overlength" in data:
        raise RuntimeError("short packet fenced or failed")
    short_success = len(re.findall(r"usb_xhci_xfer_success", hardware))
    start = len(records())
    qmp.call("input-send-event", {"events": [{"type": "rel", "data": {"axis": "x", "value": 15}}]})
    wait("emit_dx=15", start, timeout=5)
    (work / "short.json").write_text(json.dumps(dict(
        fresh=fresh, reused=reused, reused_trbs_seen_fresh=reused_trbs, batches=batches,
        verified_reads=len(reads), xfer_success_traces=short_success), indent=2) + "\n")


def active_case(action, work, gate, qmp, wait, records, disk):
    retirement = action == "retirement"
    if retirement:
        action = "remove"
    if action == "queued":
        start = len(records())
        trace_file = work / "xhci.trace"
        offset = trace_file.stat().st_size
        qmp.type("sunlightctl usb queued 3\n")
        data = wait("exit: sunlightctl usb queued 3 -> 0", start)[start:]
        match = re.search(r"queued request=(\d+) revoked cancelled retired", data)
        with trace_file.open() as stream:
            stream.seek(offset)
            if not match or "usb_msd_cmd_submit" in stream.read() or "dispatch request=" in data:
                raise RuntimeError("queued cancellation reached transport or missing retirement")
        return
    args = {"remove":"unplug 3", "cancel":"armed 3", "exit":"leave 3",
            "issuer":"issuer 3", "revoke":"revoke 3", "fence":"read 3 1 2"}[action]
    qmp.type("sunlightctl usb " + args)
    start = len(records())
    trace_offset = (work / "xhci.trace").stat().st_size
    gate.held.clear()
    gate.release.clear()
    gate.arm.set()
    gate.note("armed", action=action)
    qmp.key_edge("ret", True)
    if not gate.held.wait(4):
        raise RuntimeError("target NBD request did not arrive")
    try:
        prefix = wait("bulk-submit endpoint=", start, interval=0.001)
        data = wait("bytes=1024\n", prefix.index("bulk-submit endpoint=", start), interval=0.001)[start:]
        match = re.search(r"slot=(\d+) bulk-submit endpoint=(\d+) trb=(0x[0-9a-f]+) tag=(0x[0-9a-f]+) bytes=1024", data)
        if not match:
            raise RuntimeError("no target TD")
        slot, ep, td, tag = match.groups()
        with (work / "xhci.trace").open() as stream:
            stream.seek(trace_offset)
            raw = stream.read()
        fetch = list(re.finditer(rf"fetch_trb addr 0x0*{td[2:]}, .*? p (0x[0-9a-f]+), s 0x00000400", raw))
        if not fetch:
            raise RuntimeError("target TRB not fetched")
        packet = re.search(rf"xfer_start (\S+): slotid {slot}, epid {ep}, streamid 0\n(?:[^\n]*\n)*?usb_xhci_xfer_async (\1)\b", raw[fetch[-1].end():])
        if not packet or re.search(rf"xfer_(?:success|error) {packet[1]}:", raw[fetch[-1].end()+packet.end():]):
            raise RuntimeError("target packet not outstanding")
        gate.note("outstanding", td=td, dma=fetch[-1][1], packet=packet[1], slot=slot, endpoint=ep)
        gate.note("qmp-status", reply=qmp.call("query-status"))
        qmp.key_edge("ret", False)
        for down in (True, False):
            pos = len(records())
            qmp.call("input-send-event", {"events": [{"type":"btn","data":{"button":"left","down":down}}]})
            wait(f"buttons={int(down)} dx=0 dy=0 ack=true", pos, timeout=1, interval=0.001)
            pos = len(records())
            qmp.key_edge("shift", down)
            wait(" keyboard=", pos, timeout=1, interval=0.001)
        if action == "remove":
            from concurrent.futures import ThreadPoolExecutor
            path = work / "xhci.trace"
            offset = path.stat().st_size
            gate.note("device-del-send")
            with ThreadPoolExecutor(max_workers=1) as executor:
                reply = executor.submit(qmp.call, "device_del", {"id":"disk"})
                deadline = time.monotonic() + 0.7
                with path.open() as stream:
                    stream.seek(offset)
                    suffix = ""
                    while "usb_port_detach" not in suffix and "scsi_req_cancel" not in suffix:
                        suffix += stream.read()
                        if time.monotonic() >= deadline:
                            gate.release.set()
                            raise RuntimeError("no emulated detach/cancel before backend release")
                        time.sleep(0.001)
                gate.note("emulator-detach-or-cancel", trace=suffix.splitlines()[-8:])
                gate.release.set()
                reply.result(timeout=3)
            gate.note("device-del-reply")
            wait("cancelled generation=", start, timeout=1, interval=0.001)
            gate.note("guest-disconnect")
        elif action == "fence":
            wait("status=Timeout", start, timeout=2, interval=0.001)
            gate.note("guest-timeout-before-release")
        else:
            qmp.call("input-send-event", {"events": [{"type":"rel","data":{"axis":"x","value":37}}]})
            marker = {"cancel":"premature release denied", "exit":"exit: sunlightctl usb leave 3 -> 0",
                      "issuer":"issuer observed pending", "revoke":"revoke observed pending"}[action]
            wait(marker, start, timeout=1, interval=0.001)
            gate.note("guest-" + action)
    finally:
        gate.release.set()
    if action == "remove":
        wait("Offline ready for reconnect", start)
        wait("disable-slot result=Ok", start)
        qmp.call("device_add", disk)
        wait(f"exit: sunlightctl usb {args} -> 0", start)
    elif action == "cancel":
        wait("retained cancellation verified", start)
        wait(f"exit: sunlightctl usb {args} -> 0", start)
    elif action == "exit":
        wait("client exited during request; result discarded", start)
    elif action == "fence":
        wait("boot keyboard detached", start)
        wait("boot mouse detached", start)
    else:
        wait(f"{action} retained and denied", start)
        wait(f"exit: sunlightctl usb {args} -> 0", start)
    data = records()[start:]
    request = re.search(r"accepted request=(\d+) client=(\([^)]+\)) controller=(\d+) connection=(\d+) grant=(\d+) lba=1 bytes=1024", data)
    if not request:
        raise RuntimeError("missing correlated request")
    rid = request[1]
    complete = f"bulk-complete endpoint={ep} trb={td} actual=1024"
    if action == "cancel":
        sequence = [f"cancel receipt request={rid} active=true", "premature release denied",
                    complete, f"cancelled request={rid} transport=Ok(())", "retained cancellation verified"]
        if data.count(complete) != 1 or data.count(sequence[3]) != 1 or f"terminal request={rid} " in data:
            raise RuntimeError("duplicate or missing cancellation settlement")
        cursor = 0
        for marker in sequence:
            cursor = data.index(marker, cursor) + len(marker)
    if action == "remove":
        if (f"cancelled generation={request[4]} endpoint={ep} trb={td}" not in data
                or data.count(f"terminal request={rid} outcome=3\n") != 1
                or f"port=3 gen={request[4]} slot={slot} disable-slot result=Ok" not in data):
            raise RuntimeError("missing generation-specific removal settlement")
    if retirement:
        replay = re.search(r"\[USB-09E\] decoder old_gen=(\d+) new_gen=(\d+) old_tag=(0x\w+) new_tag=(0x\w+) old_trb=(0x\w+) new_trb=(0x\w+) slot=(\d+) ep=(\d+) dma=(0x\w+) accepted=false", data)
        if not replay or replay[1] != request[4] or replay[1] == replay[2] or replay[5] != td or replay[5] == replay[6] or replay[3] == replay[4] or (replay[7], replay[8]) != (slot, ep):
            raise RuntimeError("missing rejected old allocation on reused slot and endpoint")
        expected = f"bulk-complete endpoint={ep} trb={replay[6]} actual=1024"
        if data[replay.end():].count(expected) != 1 or "339f9cbf8622f125" not in data[replay.end():]:
            raise RuntimeError("missing genuine replacement read")
        with (work / "xhci.trace").open() as stream:
            stream.seek(trace_offset)
            hardware = stream.read()
        if not re.search(rf"fetch_trb addr 0x0*{replay[6][2:]}, .*? p 0x0*{replay[9][2:]}, s 0x00000400", hardware) or int(replay[9],16) != int(fetch[-1][1],16):
            raise RuntimeError("replacement DMA reuse not observed")
        gate.note("retirement", old=td, replacement=replay[6], dma=replay[9],
                  old_tag=replay[3], new_tag=replay[4], slot=slot, endpoint=ep,
                  old_generation=replay[1], new_generation=replay[2])
    gate.note("result", action=action, request=rid, client=request[2], controller=request[3],
              connection=request[4], grant=request[5], hid=measure(data.splitlines())["samples"])


def fnv(data):
    value = 0xcbf29ce484222325
    for byte in data:
        value = ((value ^ byte) * 0x100000001b3) & ((1 << 64) - 1)
    return f"{value:016x}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cpus", nargs="+", type=int, default=[1, 2, 4], choices=[1, 2, 4])
    parser.add_argument("--firmware", type=Path)
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--retained", action="store_true")
    modes.add_argument("--authority", action="store_true")
    parser.add_argument("--future", action="store_true")
    parser.add_argument("--write", action="store_const", const="focus", help="first disposable single-block WRITE(10)")
    parser.add_argument("--write-matrix", dest="write", action="store_const", const="matrix")
    parser.add_argument("--flush", dest="write", action="store_const", const="flush")
    parser.add_argument("--flush-matrix", dest="write", action="store_const", const="flush-matrix")
    parser.add_argument("--media-error", dest="write", action="store_const", const="media-error")
    parser.add_argument("--reconnect", dest="write", action="store_const", const="reconnect")
    parser.add_argument("--flush-uncertain", dest="write", action="store_const", const="flush-uncertain")
    parser.add_argument("--write-overlap", dest="write", action="store_const", const="write-overlap")
    parser.add_argument("--flush-overlap", dest="write", action="store_const", const="flush-overlap")
    parser.add_argument("--write-uncertain", dest="write", action="store_const", const="uncertain")
    parser.add_argument("--issuer-loss", action="store_true", help="stop and restart SM after the authority probe")
    modes.add_argument("--held-remove", action="store_true")
    modes.add_argument("--active", choices=("cancel", "remove", "retirement", "retirement-pair", "exit", "pair", "queued", "revoke", "issuer", "lifecycle", "fence"))
    modes.add_argument("--wrap", choices=("default", "success", "short", "error", "buffer"),
                       help="live bulk ring wrap scenario; the ISO must be built with the matching SUNLIGHT_USB_WRAP_CLASS")
    modes.add_argument("--short", action="store_true",
                       help="genuine bulk short packets; the ISO must be built with SUNLIGHT_USB_SHORT_TEST=1")
    parser.add_argument("--repeats", type=int, default=1)
    parser.add_argument("--guests", type=int, default=1)
    parser.add_argument("--runtime", action="store_true")
    parser.add_argument("--publication", action="store_true", help="verify grant capabilities and HID route acknowledgments during a read")
    parser.add_argument("--lifecycle", action="store_true")
    parser.add_argument("--takeover", action="store_true", help="require settled firmware preparation before the grant")
    modes.add_argument("--audit", action="store_true")
    modes.add_argument("--owner-exit", action="store_true")
    modes.add_argument("--stress", type=int, default=0)
    modes.add_argument("--timeout", action="store_true", help="hold the second read past its deadline")
    args = parser.parse_args()
    if args.future and not (args.authority and args.runtime and args.takeover):
        parser.error("--future requires --authority --runtime --takeover")
    if args.write and (not args.future or (args.write not in {"matrix", "flush-matrix", "reconnect"}
                                         and (args.cpus != [1] or args.firmware is not None))):
        parser.error("write qualification requires --future; focus and uncertainty require stock SeaBIOS with --cpus 1")
    if min(args.repeats, args.guests) < 1 or ((args.repeats, args.guests) != (1, 1) and not args.active):
        parser.error("--repeats requires active mode and a positive count")
    if (args.active or args.wrap or args.short) and not args.runtime:
        parser.error("--active requires --runtime")
    if args.issuer_loss and not args.authority:
        parser.error("--issuer-loss requires --authority")
    if args.publication and (not args.runtime or args.timeout or args.owner_exit or args.audit):
        parser.error("--publication requires a runtime read scenario")
    if (args.lifecycle or args.owner_exit or args.retained or args.held_remove or args.authority) and not args.runtime:
        parser.error("--lifecycle and --owner-exit require --runtime")
    if args.stress < 0:
        parser.error("--stress must be nonnegative")
    failures = []
    for cpus in args.cpus:
        try:
            for index in range(args.guests):
                output = args.output.resolve()
                if args.guests > 1:
                    output /= f"boot-{index+1}"
                run(args.iso.resolve(), output / f"{cpus}cpu", cpus, args.firmware, args.stress, args.timeout, args.audit, args.runtime, args.lifecycle, args.takeover, args.owner_exit, args.publication, args.retained, args.held_remove, args.authority, args.issuer_loss, args.active, args.repeats, args.future, args.wrap, args.short, args.write)
                if args.write in {"flush", "flush-matrix"}:
                    run(args.iso.resolve(), output / f"{cpus}cpu-reboot", cpus, args.firmware, 0, False,
                        runtime=True, takeover=True, future=True,
                        reboot_image=output / f"{cpus}cpu" / "resolved.img")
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
