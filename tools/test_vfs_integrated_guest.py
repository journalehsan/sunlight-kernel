#!/usr/bin/env python3
"""Exercise the ordinary trusted-state ELF through its QMP login and shell."""

import argparse
import json
import pathlib
import re
import socket
import subprocess
import time

from test_vfs_persistent_kv import verify_records


def run(elf, work, cpus, poweroff_only, login_shutdown_only=False):
    work.mkdir()
    iso = work / "guest.iso"
    drives = []
    images = {}
    with (work / "setup.log").open("wb") as log:
        def setup(*command):
            subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, check=True)

        setup("xorriso", "-indev", "target/sunlightos.iso", "-outdev", str(iso),
              "-map", str(elf), "/boot/sunlight-kernel.elf", "-boot_image", "any", "replay")
        setup("target/limine/bin/limine", "bios-install", str(iso))
        for slot, (name, label) in enumerate((("state", "SUNSTATE"), ("aux", "SUNAUX")), 10):
            image = images[name] = work / f"{name}.raw"
            setup("mkfs.fat", "-F", "32", "-n", label, "-C", str(image), "65536")
            drives += ["-drive", f"file={image},format=raw,if=none,id={name},cache=writeback",
                       "-device", f"virtio-blk-pci,drive={name},disable-modern=on,addr={slot:#x}"]

    serial = work / "serial.log"
    monitor = work / "qmp.sock"

    def read():
        return serial.read_text(errors="replace") if serial.exists() else ""

    with (work / "qemu.log").open("wb") as log, subprocess.Popen([
        "qemu-system-x86_64", "-m", "2048M", "-smp", str(cpus), "-cpu", "max",
        "-display", "none", "-no-reboot", "-nic", "none", "-boot", "d",
        "-cdrom", str(iso), "-serial", f"file:{serial}",
        "-qmp", f"unix:{monitor},server=on,wait=off", *drives,
    ], stdout=log, stderr=subprocess.STDOUT) as guest:
        def wait(pattern, timeout=45, offset=0):
            deadline = time.monotonic() + timeout
            while time.monotonic() < deadline:
                if match := re.search(pattern, read()[offset:]):
                    return match
                if guest.poll() is not None:
                    break
                time.sleep(0.2)
            raise RuntimeError(f"Missing guest evidence: {pattern}; QEMU status={guest.poll()}")

        try:
            wait(r"\[TTY\]  Login screen ready", 120)
            wait(r"\[SESSION-FOUNDATION\] SERVICE_READY PASS")
            wait(r"\[UAC\] Registered as 'uac'")
            wait(r"\[VFS-RPC\] authenticated registration status OK")
            wait(r"\[SUNLIGHT-KV\] Registered as 'sunlight-kv'")
            namespace = wait(r"\[init\] VFS namespace ready before service spawn")
            mounts = wait(r"\[FSTAB\] boot apply complete")
            services = wait(r"\[init\] base service spawn pass complete")
            if not namespace.start() < mounts.start() < services.start():
                raise RuntimeError("Boot admission markers are out of order")
            with socket.socket(socket.AF_UNIX) as connection:
                connection.settimeout(5)
                connection.connect(str(monitor))
                with connection.makefile("rwb") as stream:
                    stream.readline()

                    def request(execute, **arguments):
                        stream.write(json.dumps({"execute": execute, "arguments": arguments}).encode() + b"\n")
                        stream.flush()
                        while line := stream.readline():
                            reply = json.loads(line)
                            if "error" in reply:
                                raise RuntimeError(reply)
                            if "return" in reply:
                                return
                        raise RuntimeError("QMP disconnected")

                    def key(name):
                        request("human-monitor-command", **{"command-line": f"sendkey {name} 100"})
                        time.sleep(0.25)

                    def type_text(value):
                        keys = {" ": "spc", "/": "slash", "-": "minus", ".": "dot",
                                ":": "shift-semicolon", "\n": "ret"}
                        for character in value:
                            key(keys.get(character, "shift-" + character.lower()
                                         if character.isupper() else character))

                    def command(value, expected=None):
                        offset = len(read())
                        type_text(value + "\n")
                        match = wait(r"\[TTY\]  exit: " + re.escape(value) + r" -> (\d+)", offset=offset)
                        if match[1] != "0":
                            raise RuntimeError(f"{value}: exit {match[1]}")
                        if expected:
                            wait(r"\[TTY\]  cmd: " + re.escape(value) + r" -> .*" + expected, offset=offset)

                    request("qmp_capabilities")
                    time.sleep(4)
                    request("screendump", filename=str(work / "login-before.ppm"))
                    if poweroff_only:
                        key("shift-tab")
                        key("ret")
                    else:
                        key("ret")
                        time.sleep(1)
                        type_text("root")
                        for name in ("tab", "spc", "ret"):
                            key(name)
                        time.sleep(2)
                        request("screendump", filename=str(work / "login-after.ppm"))
                        wait(r"\[TTY\]  Login success: root")
                        wait(r"\[TTY-IPC\] shell cap lookup succeeded")
                        if not login_shutdown_only:
                            command("sunlight-kvctl put public:c2k7a integrated")
                            command("sunlight-kvctl get public:c2k7a", "integrated")
                            command("/bin/hello-linux")
                        type_text("shutdown\n")
            if guest.wait(timeout=30):
                raise RuntimeError("Guest exited unsuccessfully")
            wait(r"\[VFS-SHUTDOWN\] settlement confirmed before ACPI S5")
            wait(r"\[ACPI\] Shutdown:")
            wait(r"\[VFS-SHUTDOWN\] pre-S5 descriptions=0 refs=0")
            parents = re.findall(
                r"\[VFS-SHUTDOWN\] pre-S5 parent=(\d+) status=Vacant committed=None "
                r"active_lease=false pending_blocks=0 transport_pending=false mapping_users=Some\(0\) "
                r"flush_pending=false retained_data=0 unresolved=false "
                r"retained_dma=(\d+) reclaimed_dma=(\d+)", read()
            )
            if sorted(parents) != [("1", "20480", "0"), ("2", "20480", "0")]:
                raise RuntimeError(f"Unexpected final parent inventory: {parents}")
        finally:
            if guest.poll() is None:
                guest.terminate()
                try:
                    guest.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    guest.kill()
                    guest.wait()

    for name, image in images.items():
        with (work / f"{name}.fsck").open("wb") as log:
            subprocess.run(["fsck.fat", "-n", str(image)], stdout=log,
                           stderr=subprocess.STDOUT, check=True)
    if poweroff_only:
        print("Login-screen poweroff and closed FAT checks passed")
    elif login_shutdown_only:
        print("Authenticated shell, orderly shutdown and closed FAT checks passed")
    else:
        verify_records(images["state"], "kv.store", [(b"public:c2k7a", b"integrated")])
        print("Authenticated session, KV payload, and closed FAT checks passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--cpus", type=int, choices=(1, 2, 4), default=1)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--poweroff-only", action="store_true")
    mode.add_argument("--login-shutdown-only", action="store_true")
    args = parser.parse_args()
    run(args.elf, args.work, args.cpus, args.poweroff_only, args.login_shutdown_only)
