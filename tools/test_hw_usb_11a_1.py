"""Run the native USB FAT qualification fixtures on one xHCI controller."""
import argparse
import hashlib
import json
import re
import shutil
from pathlib import Path
import subprocess
import time

from test_hw_usb_06 import RuntimeKeyboardQmp


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def run(iso, fixture, out, removal=False, case=None, replacement=None,
        cpus=1, ovmf=None, ovmf_vars=None, cycles=1, preflight=False,
        writable=False, contender=False, fat_mode=None, fat_fault=None, ps2_shutdown=False, expect_refusal=False,
        matrix=None, hid=False, detach=None):
    if not __debug__:
        raise RuntimeError("run without -O to retain qualification assertions")
    if detach and (fat_mode != "write" or matrix or hid or fat_fault or expect_refusal
                   or ps2_shutdown != (detach == "flight")):
        raise ValueError("isolated writable removal requires PS/2 only for flight")
    if (matrix or hid) and (fat_mode != "write" or fat_fault):
        raise ValueError("matrix requires isolated clean writable profile")
    if expect_refusal and not ps2_shutdown:
        raise ValueError("refusal control requires PS/2 shutdown")
    reconnect = detach in ("reconnect", "idle-new", "open-new")
    if reconnect and (not replacement or replacement.samefile(fixture) or
                      digest(replacement) != "2514f1f01736c491798499b44cbda7469efc09d2f7de5ce667c151efe0225766"):
        raise ValueError("reconnect requires a separate verified 11A-2 B image")
    if fat_mode and (cpus not in (1, 2, 4) or cycles != 1 or case or removal or (replacement and not reconnect)
                     or preflight != (fat_mode == "write") or writable != preflight or contender != preflight):
        raise ValueError("the FAT experiment requires 1, 2 or 4 CPUs and an isolated fixture")
    if fat_mode:
        version = subprocess.check_output(["qemu-system-x86_64", "--version"], text=True)
        if version.splitlines()[0] != "QEMU emulator version 11.1.4":
            raise ValueError("FAT qualification requires audited QEMU 11.1.4")
        if ovmf or ovmf_vars:
            if (not ovmf or not ovmf_vars
                    or digest(ovmf) != "cbabb20bb33d960f9106e0d76cd0668000ffc5bbcc2de3717eb4db7806532801"
                    or digest(ovmf_vars) != "5d2ac383371b408398accee7ec27c8c09ea5b74a0de0ceea6513388b15be5d1e"):
                raise ValueError("FAT qualification requires the audited 11A-3 OVMF pair")
    if fat_fault and fat_mode != "write":
        raise ValueError("FAT faults require the isolated writable profile")
    if ps2_shutdown and fat_fault != "indeterminate" and detach != "flight":
        raise ValueError("PS/2 shutdown is used for the controller-fenced FAT case")
    out.mkdir(parents=True, exist_ok=False)
    serial = out / "serial.log"
    trace = out / "commands.trace"
    before = digest(fixture)
    if case == "replace" and replacement is None:
        raise ValueError("replacement image required")
    replacement_before = digest(replacement) if replacement else None
    command = ["qemu-system-x86_64", "-machine", "q35,i8042=off", "-smp", str(cpus),
               "-m", "1536", "-boot", "d", "-cdrom", str(iso), "-display", "none",
               "-serial", f"file:{serial}", "-qmp", "stdio", "-no-reboot",
               "-device", "virtio-rng-pci,disable-modern=on",
               "-device", "qemu-xhci,id=usb,addr=04.0,p2=3,p3=0",
               "-device", "usb-mouse,id=pointer,bus=usb.0,port=1",
               "-device", "usb-kbd,id=keyboard,bus=usb.0,port=2",
               "-blockdev", f"driver=file,node-name=rawfile,filename={fixture}" + ("" if writable else ",read-only=on"),
               "-blockdev", "driver=raw,node-name=fixture,file=rawfile" + ("" if writable else ",read-only=on"),
               "-trace", f"enable=scsi_disk_new_request,file={trace}"]
    if ps2_shutdown:
        command[2] = "q35"
        keyboard = command.index("usb-kbd,id=keyboard,bus=usb.0,port=2")
        del command[keyboard - 1:keyboard + 1]
    if replacement:
        command += ["-blockdev", f"driver=file,node-name=second,filename={replacement}" + ("" if writable and not reconnect else ",read-only=on")]
    identity = {}
    if preflight:
        import secrets
        import struct
        serial_number = secrets.randbelow(2**64 - 1) + 1
        identity = {"serial": f"{serial_number:016x}"}
        blocks = fixture.stat().st_size // 512
        first, count = (0, blocks) if fat_mode == "write" else (2, 4)
        connection = 2 if ps2_shutdown else 3
        record = [1, 127, secrets.randbelow(2**63 - 1) + 1, 0x20, 3, 0x146f4,
                  blocks, 512, first, count, 1024, 1, connection, connection + 1, serial_number]
        provision = out / "host-record"
        provision.write_bytes(struct.pack("<15Q", *record))
        command += ["-fw_cfg", f"name=opt/sunlight/block-fixture,file={provision}"]
    gate = None
    if fat_fault or hid or detach == "flight":
        from usb_read_gate import ReadGate
        with fixture.open("rb") as disk:
            boot = disk.read(512)
        if (boot[11:13] != b"\0\x02" or boot[13] != 1
                or int.from_bytes(boot[44:48], "little") != 2):
            raise ValueError("expected a 512-byte, one-sector-cluster FAT32 fixture with root cluster 2")
        root = int.from_bytes(boot[14:16], "little") + boot[16] * int.from_bytes(boot[36:40], "little")
        gate = ReadGate(fixture, out.resolve() / "nbd", out / "events.jsonl",
                        fat_fault=(root, b"HELLO   TXT", fat_fault or detach or "hid"))
        command[command.index("-blockdev"):command.index("-trace")] = [
            "-blockdev", f"driver=nbd,node-name=fixture,server.type=unix,server.path={gate.path}"]
        events = out / "trace-events"
        events.write_text("scsi_disk_new_request\nusb_xhci_stop\nusb_xhci_reset\nusb_xhci_run\n"
                          "usb_xhci_slot_disable\nusb_xhci_ep_disable\nusb_xhci_doorbell_write\n"
                          "usb_xhci_xfer_*\nusb_port_detach\nscsi_req_cancel\n")
        command[command.index("-trace") + 1] = f"events={events},file={trace}"
    if case == "flight":
        from usb_read_gate import ReadGate
        gate = ReadGate(fixture, out.resolve() / "nbd", out / "events.jsonl", read_range=(2051 * 512, 512))
        events = out / "trace-events"
        events.write_text("usb_xhci_fetch_trb\nusb_xhci_xfer_*\nscsi_disk_new_request\nusb_port_detach\nscsi_req_cancel\n")
        command[command.index("-blockdev"):] = [
            "-blockdev", f"driver=nbd,node-name=fixture,server.type=unix,server.path={gate.path},read-only=on",
            "-trace", f"events={events},file={trace}"]
    if ovmf:
        variables = out / "OVMF_VARS.fd"
        shutil.copyfile(ovmf_vars, variables)
        command += ["-drive", f"if=pflash,format=raw,unit=0,readonly=on,file={ovmf}",
                    "-drive", f"if=pflash,format=raw,unit=1,file={variables}"]
    serial.touch()
    (out / "command.json").write_text(json.dumps(command, indent=2))
    with (out / "qemu.log").open("w") as log, subprocess.Popen(command,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log, bufsize=0) as guest:
        def wait(marker, start=0, timeout=90):
            deadline = time.monotonic() + timeout
            while guest.poll() is None and time.monotonic() < deadline:
                text = serial.read_text(errors="replace")[start:]
                if (marker in text if isinstance(marker, str) else marker.search(text)):
                    return text
                if "panicked at" in text or (not gate and "[USB-FAT] failed" in text):
                    break
                time.sleep(.1)
            raise RuntimeError(f"missing {marker}; see {serial}")
        try:
            qmp = RuntimeKeyboardQmp(guest)
            wait("[USB-FW] preparation settled")
            wait("reserved PCI 00:04.0")
            wait("[USB-DIRECT] claim PCI 00:04.0")
            wait("[USB-BLK] runtime endpoint ready")
            qmp.call("device_add", dict(driver="usb-storage", id="disk", bus="usb.0", port="3", drive="fixture", **identity))
            wait("[USB-INVENTORY] source=")
            wait("sector0=Ok(())")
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
            ready = wait("[TTY]  sunshell registered as 'sshl'")
            if "[TTY-IPC] shell cap lookup succeeded" not in ready:
                qmp.key("shift")
            wait("[TTY-IPC] shell cap lookup succeeded")
            clean_contender = contender and fat_mode == "write" and not (gate or detach or matrix)
            if contender:
                launch_start = len(serial.read_text(errors="replace"))
                # Detached independent native client; it holds raw grants until
                # the legitimate attachment commits, then races them.
                probe_fence = fat_fault or detach in ("idle", "open", "idle-new", "open-new")
                qmp.type("sunlightctl usb "
                         f"{'vfs-contender-quarantine' if probe_fence else 'vfs-contender'}\n")
                if clean_contender:
                    wait("[TTY]  exit: sunlightctl usb vfs-contender -> 0", launch_start, 30)
                    ready_pattern = re.compile(
                        r"\[BLOCK-AUTH\] issue role=1 recipient=Peer\((?P<peer>(?P<pid>\d+), \d+, \d+)\)"
                        r".*?\[BLOCK-AUTH\] issue role=1 recipient=Peer\((?P=peer)\)"
                        r".*?\[VFS-RPC\] root stat parked caller=(?P=pid) request=", re.S)
                    evidence = wait(ready_pattern, launch_start, 20)
                    waiter = ready_pattern.search(evidence)["pid"]
                    writer_start = launch_start + len(evidence)
            mode = f"usb-{case}" if case and not gate else ("usb-remove" if removal else "usb-read")
            if fat_mode:
                mode = f"usb-{matrix}" if matrix else "usb-write-fat" if fat_mode == "write" else "usb-readback"
            if detach:
                writable_removal(detach, gate, qmp, guest, serial, trace, out, wait, identity)
                return
            if fat_fault:
                gate.arm.set()
                qmp.type(f"storagectl {mode}\n")
                if not gate.held.wait(40):
                    raise RuntimeError("no held FAT directory update")
                if fat_fault == "indeterminate":
                    wait("outcome=17 dma_settled=false", timeout=12)
                    gate.note("client-indeterminate")
                gate.release.set()
                wait("[USB-FAT] provider quarantine latched")
                wait("[USB-FAT] write /mnt/HELLO.TXT error=")
                wait("[USB-FAT] post-fault read denied")
                wait("[USB-FAT] post-fault mkdir denied")
                wait("[USB-FAT] fresh grants denied")
                wait("[USB-FAT] quarantine contender result=PASS")
                wait("[USB-FAT] post-fault unmount denied")
                wait("[USB-FAT] post-fault mount denied")
                wait(f"[TTY]  exit: storagectl {mode} -> 1")
                if fat_fault == "media-error" or ps2_shutdown:
                    qmp.type("shutdown")
                    qmp.key_edge("ret", True)
                else:
                    qmp.call("system_powerdown")
                if expect_refusal:
                    wait("[VFS-SHUTDOWN] S5 blocked by unsettled controller DMA")
                    wait("[TTY] shutdown settlement rejected")
                    start = len(serial.read_text(errors="replace"))
                    qmp.type("shutdown")
                    qmp.key_edge("ret", True)
                    wait("[VFS-SHUTDOWN] S5 blocked by unsettled controller DMA", start)
                    wait("[TTY] shutdown settlement rejected", start)
                try:
                    status = guest.wait(timeout=30)
                except subprocess.TimeoutExpired:
                    status = None
                (out / "shutdown.json").write_text(json.dumps(dict(status=status)))
                if ps2_shutdown and not expect_refusal:
                    text = serial.read_text(errors="replace")
                    if status != 0 or "[ACPI] Writing S5 " not in text:
                        raise RuntimeError("terminal shutdown did not reach guest S5")
                    if cpus > 1 and "[USB-TERM] settlement phase=Settled verify=true" not in text:
                        raise RuntimeError("SMP terminal settlement did not linearize")
                return
            if hid:
                gate.arm.set()
                qmp.type(f"storagectl {mode}\n")
                for op, (held, release) in gate.hid_holds.items():
                    if not held.wait(60):
                        raise RuntimeError("HID storage command never reached NBD")
                    try:
                        exercise_hid(qmp, serial, wait, gate, op)
                    finally:
                        release.set()
                wait("[USB-CONTENDER] result=PASS")
            elif gate:
                qmp.type(f"storagectl {mode}")
                gate.arm.set()
                qmp.key_edge("ret", True)
                if not gate.held.wait(8):
                    raise RuntimeError("no held filesystem sector")
                detach_outstanding(gate, serial, trace, qmp)
                qmp.key_edge("ret", False)
                wait("[USB-VFS] withdrawn mount=")
            elif cycles == 1:
                qmp.type(f"storagectl {mode}\n")
                if clean_contender:
                    wait("[EXEC] storagectl fg pid=", writer_start, 30)
                    wait("[USB-FAT] mounting source=", writer_start, 35)
                    wait(f"process_mark_finished pid={waiter} name='sunlightctl' reason=exit code=0",
                         writer_start, 45)
                if contender:
                    wait("[USB-CONTENDER] result=PASS")
            else:
                with (out / "cycles.jsonl").open("w", buffering=1) as ledger:
                    for cycle in range(1, cycles + 1):
                        start = len(serial.read_text(errors="replace"))
                        qmp.type(f"storagectl {mode}\n")
                        evidence = wait(f"[TTY]  exit: storagectl {mode} -> 0", start)
                        mounts = re.findall(r"^\[USB-FAT\] mount=(\d+) source=(\d+)$", evidence, re.M)
                        release = re.findall(r"^\[VFS-N1O\] released lease=(\d+)$", evidence, re.M)
                        grants = set(re.findall(r"^\[USB-BLK\] accepted .* grant=(\d+) lba=", evidence, re.M))
                        assert len(mounts) == len(release) == len(grants) == 1, evidence
                        assert f"[USB-FAT] unmounted mount={mounts[0][0]}" in evidence
                        assert f"[VFS-SHUTDOWN] revoked USB grant lease={release[0]}" in evidence
                        ledger.write(json.dumps(dict(cycle=cycle, mount=mounts[0][0],
                            source=mounts[0][1], lease=release[0], grant=grants.pop())) + "\n")
            if not gate and (removal or case):
                wait("[USB-FAT] remove armed")
                qmp.call("device_del", {"id": "disk"})
                wait("[USB-INVENTORY] removed source=")
                if case != "closed":
                    wait("[USB-FAT] invalidated attachment rejected")
                if removal or case == "replace":
                    qmp.call("device_add", dict(driver="usb-storage", id="replacement", bus="usb.0", port="3",
                                                drive="second" if replacement else "fixture", **identity))
                    wait("[USB-FAT] old descriptor rejected replacement=")
                if case == "replace":
                    wait("[USB-FAT] verified replacement mount=")
                elif case:
                    wait("[USB-VFS] withdrawn mount=")
            elif not gate or hid:
                wait("[USB-FAT] unmounted", timeout=480 if matrix else 90)
            wait(f"[TTY]  exit: storagectl {mode} -> {1 if gate and not hid else 0}")
            if fat_mode == "write":
                wait("[VFS-SHUTDOWN] confirmed writable USB withdrawal")
            if fat_mode:
                for name in ("HELLO.TXT", "STRIDE.BIN"):
                    wait(f"[USB-FAT] reopened and verified /mnt/{name}")
            qmp.type("shutdown")
            try:
                qmp.key_edge("ret", True)
            except (OSError, EOFError, json.JSONDecodeError):
                pass
            status = guest.wait(timeout=45)
            (out / "shutdown.json").write_text(json.dumps(dict(status=status)))
            assert status == 0 and "[ACPI] Writing S5 " in serial.read_text(errors="replace")
            if gate and not hid:
                text = serial.read_text(errors="replace")
                event = next(json.loads(line) for line in (out / "events.jsonl").read_text().splitlines()
                             if json.loads(line)["event"] == "outstanding")
                assert f"terminal request={event['request']} outcome=3\n" in text
                assert f"cancelled generation=3 endpoint=3 trb=0x{event['trb']}" in text
        finally:
            if guest.poll() is None:
                guest.terminate()
                guest.wait(timeout=15)
            if gate:
                gate.close()
            after = digest(fixture)
            replacement_after = digest(replacement) if replacement else None
            (out / "hashes.json").write_text(json.dumps(dict(
                before=before, after=after, iso=digest(iso),
                replacement_before=replacement_before, replacement_after=replacement_after)))
            if fat_mode != "write":
                assert before == after
            if replacement:
                assert replacement_before == replacement_after
            text = serial.read_text(errors="replace")
            (out / "cpu.json").write_text(json.dumps(dict(
                cpus=cpus,
                online=re.findall(r"\[SCHED\] Per-core work-stealing scheduler: (\d+) online core", text),
                settlement=re.findall(r"\[USB-TERM\] settlement .+", text),
                term_pci=re.findall(r"\[USB-TERM\] PCI .+", text),
            ), indent=2))
    if fat_mode == "write":
        assert before != after
        return
    for line in trace.read_text().splitlines():
        if "scsi_disk_new_request" not in line:
            continue
        assert line.split("data=")[1][:2] not in {"0a", "2a", "aa", "8a", "35", "91"}, line


def writable_removal(case, gate, qmp, guest, serial, trace, out, wait, identity):
    mode = "usb-write-fat" if gate else "usb-remove" if case == "reconnect" else f"usb-{case}"
    if gate:
        gate.arm.set()
    qmp.type(f"storagectl {mode}\n")
    if gate:
        if not gate.held.wait(60):
            raise RuntimeError("no metadata WRITE at NBD")
        log = serial.read_text(errors="replace")
        req = re.findall(r"accepted request=(\d+) .* lba=2050 bytes=512", log)[-1]
        assert f"WRITE10 request={req} " not in log
        assert "data=2a 00 00 00 08 02 " in trace.read_text().split("scsi_disk_new_request")[-1]
        gate.note("submitted-before-detach", request=req)
        detach_held(gate, trace, qmp)
    else:
        wait("[USB-FAT] remove armed")
        qmp.call("device_del", {"id": "disk"})
    wait("[USB-INVENTORY] removed source=")
    if case in ("held", "reconnect", "idle", "open", "idle-new", "open-new"):
        wait("[USB-FAT] invalidated attachment rejected")
    if case in ("reconnect", "idle-new", "open-new"):
        qmp.call("device_add", dict(driver="usb-storage", id="replacement", bus="usb.0",
                                    port="3", drive="second", **identity))
        wait("[USB-FAT] old descriptor rejected replacement=2" if case == "reconnect"
             else "[USB-FAT] replacement isolated source=2")
    wait(f"[TTY]  exit: storagectl {mode} -> {int(bool(gate))}")
    qmp.type("shutdown")
    qmp.key_edge("ret", True)
    try:
        status = guest.wait(timeout=30)
    except subprocess.TimeoutExpired:
        status = None
    (out / "shutdown.json").write_text(json.dumps(dict(status=status)))
    assert status == 0 and "[ACPI] Writing S5 " in serial.read_text(errors="replace")


def exercise_hid(qmp, serial, wait, gate, op):
    def records():
        return serial.read_text(errors="replace")

    def edge(event, marker, slot):
        start = len(records())
        if slot == 1:
            qmp.call("input-send-event", {"events": [event]})
        else:
            qmp.key_edge("shift", event)
        lines = wait(marker, start, timeout=2).splitlines()
        rx = next(line for line in lines if "[USB-HID-RX]" in line and f"slot={slot} " in line)
        pub = next(line for line in lines if marker in line)
        gate.note("hid-edge", op=op, input=event, rx=rx, ack=pub)

    request = re.findall(r"accepted request=(\d+) .* lba=(\d+) bytes=(\d+)", records())[-1]
    assert request[1:] == (("2050", "512") if op == 1 else ("0", "0"))
    edge({"type": "rel", "data": {"axis": "x", "value": 23}}, "dx=23 dy=0 ack=true", 1)
    for down in (True, False):
        edge({"type": "btn", "data": {"button": "left", "down": down}},
             f"buttons={int(down)} dx=0 dy=0 ack=true", 1)
        edge(down, " keyboard=2 attached=true", 2)
    assert not re.search(rf"(WRITE10|SYNC10|terminal) request={request[0]} ", records())
    gate.note("hid-complete-before-reply", request=request[0])


def detach_outstanding(gate, serial, trace, qmp):
    deadline = time.monotonic() + 0.9
    while time.monotonic() < deadline:
        text = serial.read_text(errors="replace")
        accepted = re.findall(r"accepted request=(\d+) client=\(3, \d+\).*? lba=2051 bytes=512", text)
        if not accepted:
            continue
        request = accepted[-1]
        dispatch = text.rfind(f"dispatch request={request}\n")
        submit = re.search(r"slot=(\d+) bulk-submit endpoint=(\d+) trb=0x(\w+) .*?bytes=512", text[dispatch:])
        if not submit or f"terminal request={request} " in text[dispatch:]:
            continue
        slot, ep, td = submit.groups()
        raw = trace.read_text()
        fetch = list(re.finditer(rf"fetch_trb addr 0x0*{td}, .*? p (0x\w+), s 0x00000200", raw))
        if not fetch:
            continue
        suffix = raw[fetch[-1].end():]
        packet = re.search(rf"xfer_start (\S+): slotid {slot}, epid {ep}, streamid 0\n(?:[^\n]*\n)*?usb_xhci_xfer_async (\1)\b", suffix)
        if packet and not re.search(rf"xfer_(success|error) {packet[1]}:", suffix[packet.end():]):
            break
    else:
        raise RuntimeError("no matching outstanding filesystem TD")
    gate.note("outstanding", request=request, trb=td, dma=fetch[-1][1], packet=packet[1])
    detach_held(gate, trace, qmp)


def detach_held(gate, trace, qmp):
    from concurrent.futures import ThreadPoolExecutor
    with ThreadPoolExecutor(max_workers=1) as executor:
        offset = trace.stat().st_size
        future = executor.submit(qmp.call, "device_del", {"id": "disk"})
        try:
            deadline = time.monotonic() + 0.7
            with trace.open() as stream:
                stream.seek(offset)
                suffix = ""
                while time.monotonic() < deadline:
                    suffix += stream.read()
                    if "usb_port_detach" in suffix or "scsi_req_cancel" in suffix:
                        gate.note("emulator-detach-or-cancel", trace=suffix.splitlines()[-8:])
                        break
                else:
                    raise RuntimeError("no detach before backend release")
        finally:
            gate.release.set()
        future.result(timeout=3)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(__doc__)
    for arg in ("iso", "fixture", "out"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--removal", action="store_true")
    parser.add_argument("--fat-fault", choices=("media-error", "indeterminate"))
    parser.add_argument("--ps2-shutdown", action="store_true")
    parser.add_argument("--expect-refusal", action="store_true")
    parser.add_argument("--detach", choices=("closed", "held", "flight", "reconnect", "idle", "open", "idle-new", "open-new"))
    parser.add_argument("--hid", action="store_true")
    parser.add_argument("--matrix", choices=("matrix", "stress"))
    parser.add_argument("--fat-mode", choices=("write", "readback"))
    parser.add_argument("--preflight", action="store_true")
    parser.add_argument("--writable", action="store_true",
                        help="attach the disposable fixture without host write protection")
    parser.add_argument("--contender", action="store_true",
                        help="run the detached independent native writer after login")
    parser.add_argument("--case", choices=("closed", "held", "replace", "flight"))
    parser.add_argument("--replacement", type=Path)
    parser.add_argument("--cpus", type=int, choices=(1, 2, 4), default=1)
    parser.add_argument("--ovmf", type=Path)
    parser.add_argument("--ovmf-vars", type=Path)
    parser.add_argument("--cycles", type=int, choices=range(1, 21), default=1,
                        metavar="1..20")
    args = parser.parse_args()
    if bool(args.ovmf) != bool(args.ovmf_vars):
        parser.error("--ovmf and --ovmf-vars must be supplied together")
    if args.cycles > 1 and (args.removal or args.case or args.replacement):
        parser.error("mount cycling keeps the original device connected")
    run(**vars(args))
