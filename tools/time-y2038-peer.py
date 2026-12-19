#!/usr/bin/env python3
"""Private Ethernet peer for one disposable SunlightOS QEMU guest."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import datetime
import json
import re
import socket
import struct
import subprocess
import threading
import time
from pathlib import Path

from voice_recorder_qmp import Qmp

PEER_MAC = bytes.fromhex("525400abcdef")
PEER_IP = socket.inet_aton("10.0.2.2")
GUEST_IP = socket.inet_aton("10.0.2.15")
ALL_IP = b"\xff" * 4
EPOCH_DIFF = 2_208_988_800


def checksum(data):
    if len(data) % 2:
        data += b"\0"
    value = sum(struct.unpack(f"!{len(data) // 2}H", data))
    while value > 0xffff:
        value = (value & 0xffff) + (value >> 16)
    return value ^ 0xffff


def udp(mac, ip, source, dest, data):
    payload = struct.pack("!4H", source, dest, 8 + len(data), 0) + data
    header = struct.pack("!BBHHHBBH4s4s", 0x45, 0, 20 + len(payload), 0, 0,
                         64, 17, 0, PEER_IP, ip)
    return (mac + PEER_MAC + b"\x08\x00" + header[:10]
            + struct.pack("!H", checksum(header)) + header[12:] + payload)


def dhcp(request):
    options = request[240:]
    while options and options[0] != 255:
        if options[0] == 53 and len(options) >= 3:
            kind = options[2]
            break
        options = options[2 + options[1]:] if options[0] else options[1:]
    else:
        return None
    if kind not in (1, 3):
        return None
    answer = bytearray(240)
    answer[:4] = b"\x02\x01\x06\x00"
    answer[4:8] = request[4:8]
    answer[16:24] = GUEST_IP + PEER_IP
    answer[28:44] = request[28:44]
    answer[236:240] = b"\x63\x82\x53\x63"
    return (answer + bytes([53, 1, 2 if kind == 1 else 5, 54, 4]) + PEER_IP
            + b"\x01\x04\xff\xff\xff\x00\x03\x04" + PEER_IP
            + b"\x06\x04" + PEER_IP + b"\x33\x04\x00\x00\x0e\x10\xff")


def dns(request):
    end = 12
    while end < len(request) and request[end]:
        end += request[end] + 1
    question = request[12:end + 5]
    if question[-4:] != b"\x00\x01\x00\x01":
        return None
    return (request[:2] + b"\x81\x80\x00\x01\x00\x01\x00\x00\x00\x00"
            + question + b"\xc0\x0c\x00\x01\x00\x01\x00\x00\x00\x3c\x00\x04" + PEER_IP)


def reply(frame, mode, stamp, log):
    if len(frame) < 42:
        return None
    mac = frame[6:12]
    if frame[12:14] == b"\x08\x06":
        if frame[20:22] == b"\x00\x01" and frame[38:42] == PEER_IP:
            return (mac + PEER_MAC + frame[12:20] + b"\x00\x02"
                    + PEER_MAC + PEER_IP + frame[22:32])
        return None
    if frame[12:14] != b"\x08\x00" or frame[23] != 17:
        return None
    offset = 14 + 4 * (frame[14] & 15)
    source, dest, length, _ = struct.unpack_from("!4H", frame, offset)
    request = frame[offset + 8:offset + length]
    if dest == 67 and len(request) >= 240:
        if data := dhcp(request):
            log.write(json.dumps({"dhcp": data[242]}) + "\n")
            return udp(mac, ALL_IP, dest, source, data)
    if dest == 53 and len(request) >= 17:
        if data := dns(request):
            log.write(json.dumps({"dns_query_hex": request.hex()}) + "\n")
            return udp(mac, GUEST_IP, dest, source, data)
    if dest == 123 and len(request) >= 48:
        origin = request[40:48]
        if mode == "invalid":
            origin = b"\xff" * 8
        data = b"\x24\x02\x06\xec" + bytes(12) + stamp + origin + stamp + stamp
        log.write(json.dumps({"mode": mode, "request": request.hex(),
                              "response": data.hex() if mode != "drop" else None}) + "\n")
        if mode != "drop":
            return udp(mac, GUEST_IP, dest, source, data)
    return None


def run(args):
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    rtc = args.rtc
    unix = int(datetime.datetime.fromisoformat(args.utc).replace(tzinfo=datetime.timezone.utc).timestamp())
    ntp = unix + EPOCH_DIFF
    stamp = struct.pack("!II", ntp % 2**32, args.fraction)
    serial = out / "serial.log"
    report = {"requested": args.utc, "requested_unix": unix, "expected_era": ntp // 2**32,
              "fraction": args.fraction, "mode": args.mode}
    peer, device = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
    with peer, device, (out / "qemu.log").open("wb") as vm_log, (out / "peer.jsonl").open("w", buffering=1) as log:
        command = ["qemu-system-x86_64", "-accel", "tcg", "-cpu", "max", "-m", "1536",
                   "-smp", "2", "-display", "none", "-boot", "d", "-no-reboot",
                   "-cdrom", str(args.iso.resolve()), "-rtc", f"base={rtc},clock=vm",
                   "-serial", f"file:{serial}",
                   "-netdev", f"socket,id=peer,fd={device.fileno()}",
                   "-device", "virtio-net-pci,netdev=peer,disable-modern=on",
                   "-device", "virtio-rng-pci,disable-modern=on"]
        report["command"] = command
        guest = subprocess.Popen(command, pass_fds=(device.fileno(),), stdout=vm_log, stderr=vm_log)
        device.close()
        peer.settimeout(0.1)
        deadline = time.monotonic() + args.timeout
        pattern = ("[timed] NTP sync OK" if args.mode == "valid" else
                   "[timed] NTP attempt failed: " + {"drop": "Timeout", "invalid": "InvalidResponse",
                   "no-reference": "ClockUpdate"}[args.mode])
        try:
            while time.monotonic() < deadline and guest.poll() is None:
                try:
                    frame = peer.recv(65536)
                except TimeoutError:
                    pass
                else:
                    if response := reply(frame, args.mode, stamp, log):
                        peer.send(response)
                if serial.exists():
                    matches = [line for line in serial.read_text(errors="replace").splitlines()
                               if pattern in line]
                    if matches and not args.wait_full:
                        report["timed"] = matches[-1]
                        break
                    if matches:
                        report["timed"] = matches[-1]
            report["observed"] = "timed" in report
        finally:
            if guest.poll() is None:
                guest.terminate()
                guest.wait(timeout=5)
            report["qemu_exit"] = guest.returncode
            if serial.exists():
                history = serial.read_text(errors="replace")
                report["boot_utc"] = re.findall(r"rtc: decoded_utc=(\S+)", history)
                report["wall_steps"] = [int(value) for value in
                                        re.findall(r"wall: ntp_step utc_unix=(\d+)", history)]
                report["attempts"] = re.findall(r"\[timed\] NTP [^\n]+", history)
                if result := re.search(r"server_unix=(\d+)", report.get("timed", "")):
                    report["selected_unix"] = int(result[1])
                    report["selected_era"] = (report["selected_unix"] + EPOCH_DIFF) // 2**32
            (out / "result.json").write_text(json.dumps(report, indent=2) + "\n")
    return report


def matrix(args):
    epochs = {
        "2026": ("2026-12-18T23:58:30", "2026-12-19T00:00:00", "valid"),
        "2036-before": ("2036-02-07T06:26:44", "2036-02-07T06:28:14", "valid"),
        "2036-after": ("2036-02-07T06:26:44", "2036-02-07T06:28:17", "valid"),
        "2038-last": ("2038-01-19T03:12:37", "2038-01-19T03:14:07", "valid"),
        "2038-next": ("2038-01-19T03:12:37", "2038-01-19T03:14:08", "valid"),
        "2040": ("2039-12-31T23:58:30", "2040-01-01T00:00:00", "valid"),
        "2100": ("2100-02-28T23:58:30", "2100-03-01T00:00:00", "valid"),
        "2106": ("2106-02-07T06:26:46", "2106-02-07T06:28:16", "valid"),
        "2262": ("2262-04-11T23:45:47", "2262-04-11T23:47:17", "valid"),
        "2400": ("2400-02-28T23:58:30", "2400-02-29T00:00:00", "valid"),
        "9999": ("9999-12-31T23:55:30", "9999-12-31T23:57:00", "valid"),
        "invalid-origin": ("2026-12-18T23:58:30", "2026-12-19T00:00:00", "invalid"),
        "unavailable": ("2026-12-18T23:58:30", "2026-12-19T00:00:00", "drop"),
        "invalid-reference": ("1965-12-19T00:00:00", "2026-12-19T00:00:00", "no-reference"),
    }

    def one(item):
        name, (rtc, utc, mode) = item
        return name, run(argparse.Namespace(**{**vars(args), "out": args.out / name,
                                              "rtc": rtc, "utc": utc, "mode": mode}))

    args.out.mkdir(parents=True, exist_ok=False)
    with ThreadPoolExecutor(max_workers=args.jobs) as workers:
        results = dict(workers.map(one, epochs.items()))
    (args.out / "result.json").write_text(json.dumps(results, indent=2) + "\n")


def desktop(args):
    out = args.out.resolve()
    out.mkdir(parents=True, exist_ok=False)
    serial = out / "serial.log"
    media = out / "MEDIA.raw"
    boot = out / "BOOT.raw"
    for image in [boot, media]:
        subprocess.run(["mkfs.fat", "-F", "32", "-n", image.stem, "-C", image, "65536"], check=True)
    for source, destination in [(args.probe, "Y2038.ELF"), (args.shutdown, "S5.ELF")]:
        subprocess.run(["mcopy", "-i", media, source, "::" + destination], check=True)
    peer, device = socket.socketpair(socket.AF_UNIX, socket.SOCK_DGRAM)
    rtc = "2036-02-07T06:20:00"
    sock = out / "qmp.sock"
    read = lambda: serial.read_text(errors="replace") if serial.exists() else ""
    report = {}
    with peer, device, (out / "qemu.log").open("wb") as log, (out / "peer.jsonl").open("w", buffering=1) as peer_log:
        command = ["qemu-system-x86_64", "-accel", "tcg", "-cpu", "max", "-m", "1536",
                   "-smp", "2", "-display", "none", "-boot", "d", "-no-reboot",
                   "-cdrom", str(args.iso.resolve()), "-rtc", f"base={rtc},clock=vm",
                   "-serial", f"file:{serial}", "-qmp", f"unix:{sock},server=on,wait=off",
                   "-netdev", f"socket,id=peer,fd={device.fileno()}",
                   "-device", "virtio-net-pci,netdev=peer,disable-modern=on",
                   "-device", "virtio-rng-pci,disable-modern=on",
                   "-audiodev", "none,id=snd0", "-device", "intel-hda",
                   "-device", "hda-micro,audiodev=snd0"]
        for image in [boot, media]:
            command += ["-drive", f"file={image},format=raw,if=none,id={image.stem},snapshot=on",
                        "-device", f"virtio-blk-pci,drive={image.stem},disable-modern=on"]
        report["command"] = command
        guest = subprocess.Popen(command, pass_fds=(device.fileno(),), stdout=log, stderr=log)
        device.close()
        peer.settimeout(0.2)
        qmp = None

        def serve():
            case = -1
            delta_by_case = [1, -1, 3600, -3600]
            while guest.poll() is None:
                try:
                    frame = peer.recv(65536)
                except TimeoutError:
                    continue
                epoch = 2085978230
                mode = "valid"
                attempts = re.findall(r"Y2038 armed case=(\d+)", read())
                if attempts:
                    case = int(attempts[-1])
                    if frame[12:14] == b"\x08\x00" and frame[23] == 17:
                        offset = 14 + 4 * (frame[14] & 15)
                        if len(frame) >= offset + 56 and frame[offset + 2:offset + 4] == b"\x00\x7b":
                            origin = struct.unpack_from("!I", frame, offset + 48)[0]
                            if case < 4:
                                era = 1 if origin < 2**31 else 0
                                epoch = era * 2**32 + origin - EPOCH_DIFF + delta_by_case[case]
                            else:
                                epoch = [2085978497, 2147483648][case - 4]
                            peer_log.write(json.dumps({"case": case, "requested_unix": epoch}) + "\n")
                stamp = struct.pack("!II", (epoch + EPOCH_DIFF) % 2**32, 0xffffffff)
                if response := reply(frame, mode, stamp, peer_log):
                    peer.send(response)

        worker = threading.Thread(target=serve, daemon=True)
        worker.start()

        def wait(pattern, timeout=40, offset=0):
            end = time.monotonic() + timeout
            while time.monotonic() < end and guest.poll() is None:
                source = read()
                if failure := re.search(r"Y2038 FAIL[^\n]*|\[KERNEL PANIC\][^\n]*", source):
                    raise RuntimeError(failure[0])
                if match := re.search(pattern, source[offset:]):
                    return match
                time.sleep(0.1)
            raise RuntimeError(f"did not observe {pattern!r}")

        def key(*names):
            qmp.call("send-key", {"keys": [{"type": "qcode", "data": name} for name in names],
                                  "hold-time": 60})
            time.sleep(0.16)

        def type_keys(content):
            for char in content:
                if char.isupper():
                    key("shift", char.lower())
                else:
                    key({"/": "slash", ".": "dot", " ": "spc", "-": "minus", "\n": "ret"}.get(char, char))

        def launch(name, pattern):
            offset = len(read())
            key("meta_l", "k")
            time.sleep(0.55)
            if name == "terminal" and args.tasks_only:
                for _ in range(len("tasks")):
                    key("backspace")
            type_keys(name + "\n")
            return wait(pattern, offset=offset)

        def shot(name):
            qmp.call("screendump", {"filename": str(out / f"{name}.png"), "format": "png"})

        def close_tasks(pid):
            key("down")
            key("ret")
            time.sleep(1)
            shot("tasks-uptime")
            key("f5")
            time.sleep(2)
            shot("tasks-uptime-refresh")
            key("ctrl", "q")
            wait(rf"app_window_detached pid={pid}\b", 15)
            wait(rf"process_reaped pid={pid}\b", 20)

        try:
            wait(r"\[TTY\]  Login screen ready", 160)
            wait(r"\[SESSION-FOUNDATION\] SERVICE_READY PASS")
            qmp = Qmp(str(sock))
            qmp.socket.settimeout(8)
            key("ret")
            type_keys("root\n")
            wait(r"\[VORTEX\] wallpaper decode ok")
            report["desktop"] = True
            shot("desktop")
            if args.tasks_only:
                task_pattern = r"Tasks Monitor phase=window_visible_on_screen[^\n]+pid=(\d+)"
                for attempt in range(3):
                    key("esc")
                    offset = len(read())
                    key("meta_l", "k")
                    time.sleep(2)
                    for _ in range(8):
                        key("backspace")
                    type_keys("tasks")
                    shot(f"tasks-query-{attempt}")
                    key("ret")
                    try:
                        tasks = wait(task_pattern, 12, offset)
                        break
                    except RuntimeError:
                        if attempt == 2:
                            raise
                report["tasks_pid"] = int(tasks[1])
                shot("tasks-first")
                time.sleep(3)
                shot("tasks-refresh")
                close_tasks(tasks[1])
                report["tasks_closed"] = True
                shot("tasks-after")
            launch("terminal", r"Sunlight Terminal phase=window_visible_on_screen")
            wait(r"\[TERM\] focus gained")
            if not args.tasks_only:
                type_keys("/mnt/Y2038.ELF\n")
                probe_pid = wait(r"\[EXEC\] /mnt/Y2038\.ELF fg pid=(\d+)")[1]
                wait(r"Y2038 PASS", 220)
                wait(rf"process_reaped pid={probe_pid}\b")
                report["probe"] = True
                type_keys("sunlightctl restart timed\n")
                wait(r"\[timed\] Registered as 'timed'", 35, offset=read().find("Y2038 PASS"))
                report["timed_restarted"] = True
                wait(r"\[timed\] NTP sync OK", 35, offset=read().find("Y2038 PASS"))
                report["timed_resynchronized"] = True
            type_keys("/mnt/S5.ELF\n")
            report["shutdown_exit"] = guest.wait(timeout=40)
            report["guest_s5"] = "[ACPI] Writing S5" in read()
        except Exception as error:
            report["failure"] = str(error)
            if qmp is not None and guest.poll() is None:
                try:
                    shot("failure")
                except Exception:
                    pass
        finally:
            if guest.poll() is None:
                guest.terminate()
                guest.wait(timeout=8)
            worker.join(timeout=1)
            if qmp is not None:
                qmp.stream.close()
                qmp.socket.close()
            report["qemu_exit"] = guest.returncode
            (out / "result.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("rtc", nargs="?")
    parser.add_argument("utc", nargs="?")
    parser.add_argument("--fraction", type=lambda raw: int(raw, 0), default=0xc0000000)
    parser.add_argument("--mode", choices=["valid", "invalid", "drop", "no-reference"], default="valid")
    parser.add_argument("--timeout", type=int, default=150)
    parser.add_argument("--matrix", action="store_true")
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--wait-full", action="store_true")
    parser.add_argument("--desktop", action="store_true")
    parser.add_argument("--tasks-only", action="store_true")
    parser.add_argument("--desktop-suite", action="store_true")
    parser.add_argument("--probe", type=Path)
    parser.add_argument("--shutdown", type=Path)
    args = parser.parse_args()
    if args.matrix:
        matrix(args)
    elif args.desktop or args.desktop_suite:
        if not args.probe or not args.shutdown:
            parser.error("desktop mode requires probe and shutdown ELFs")
        if args.desktop_suite:
            with ThreadPoolExecutor(max_workers=2) as workers:
                tuple(workers.map(desktop, [
                    argparse.Namespace(**{**vars(args), "out": args.out / label, "tasks_only": mode})
                    for label, mode in [("deadlines", False), ("tasks", True)]
                ]))
        else:
            desktop(args)
    else:
        if not args.rtc or not args.utc:
            parser.error("rtc and utc are required outside matrix mode")
        run(args)
