#!/usr/bin/env python3
"""Run the isolated protected-boot login-to-poweroff smoke test."""

import json
import pathlib
import re
import shutil
import socket
import subprocess
import sys
import time


def require_settled_shutdown(output):
    def after(marker, position):
        found = output.find(marker, position)
        if found < 0:
            raise RuntimeError(f"missing ordered shutdown evidence: {marker}")
        return found + len(marker)

    start = after("[TTY]  Shutdown requested from login screen", 0)
    settled = after("[VFS-SHUTDOWN] service settlement complete", start)
    leases = set()
    for parent in (1, 2):
        before = re.search(
            rf"^\[VFS-SHUTDOWN\] before parent={parent} status=Active "
            r"committed=Some\((\d+)\) active_lease=true\b",
            output[start:settled], re.MULTILINE,
        )
        if before is None:
            raise RuntimeError(f"parent {parent}: missing active lease at shutdown")
        lease = before.group(1)
        if lease in leases:
            raise RuntimeError(f"parent {parent}: duplicate lease identity at shutdown")
        leases.add(lease)
        synced = after(f"[VFS-SHUTDOWN] synchronized lease={lease}\n", start + before.end())
        released = after(f"[VFS-SHUTDOWN] released lease={lease}\n", synced)
        if released > settled:
            raise RuntimeError(f"parent {parent}: release followed service settlement")

    confirmed = after("[VFS-SHUTDOWN] settlement confirmed before ACPI S5", settled)
    if "[VFS-SHUTDOWN] pre-S5 descriptions=0 refs=0\n" not in output[settled:confirmed]:
        raise RuntimeError("live filesystem descriptions or references before S5")
    for parent in (1, 2):
        if not re.search(
            rf"^\[VFS-SHUTDOWN\] pre-S5 parent={parent} status=Vacant committed=None "
            r"active_lease=false pending_blocks=0 transport_pending=false mapping_users=Some\(0\) "
            r"flush_pending=false retained_data=0 unresolved=false\b",
            output[settled:confirmed], re.MULTILINE,
        ):
            raise RuntimeError(f"parent {parent}: missing settled pre-S5 inventory")
    acpi = after("[ACPI] Shutdown:", confirmed)
    s5 = after("[ACPI] Writing S5 ", acpi)
    if output.find("[ACPI] Writing S5 ") + len("[ACPI] Writing S5 ") != s5:
        raise RuntimeError("an earlier ACPI S5 preceded confirmed settlement")


def main():
    elf, work = map(pathlib.Path, sys.argv[1:])
    work.mkdir()
    target = pathlib.Path("target")
    iso = work / "guest.iso"
    with (work / "iso.log").open("wb") as log:
        subprocess.run([
            "xorriso", "-indev", str(target / "sunlightos.iso"), "-outdev", str(iso),
            "-map", str(elf), "/boot/sunlight-kernel.elf", "-boot_image", "any", "replay",
        ], stdout=log, stderr=subprocess.STDOUT, check=True)
        subprocess.run([str(target / "limine/bin/limine"), "bios-install", str(iso)],
                       stdout=log, stderr=subprocess.STDOUT, check=True)
    payload = b"C2J3A native boot fixture\n"
    (work / "HELLO.TXT").write_bytes(payload)
    drive_args = []
    for index, name in enumerate(("boot", "other"), start=10):
        image = work / f"{name}.raw"
        subprocess.run(["mkfs.fat", "-F", "32", "-C", str(image), "65536"], check=True)
        subprocess.run(["mcopy", "-i", str(image), str(work / "HELLO.TXT"), "::HELLO.TXT"], check=True)
        shutil.copyfile(image, work / f"{name}.before")
        drive_args += ["-drive", f"file={image},format=raw,if=none,id={name},cache=writeback",
                       "-device", f"virtio-blk-pci,drive={name},disable-modern=on,addr={index:#x}"]
    serial = work / "serial.log"
    monitor = work / "qmp.sock"
    with (work / "qemu.log").open("wb") as log, subprocess.Popen([
        "qemu-system-x86_64", "-m", "2048M", "-smp", "1", "-cpu", "max",
        "-display", "none", "-no-reboot", "-nic", "none", "-boot", "d",
        "-cdrom", str(iso), "-serial", f"file:{serial}",
        "-qmp", f"unix:{monitor},server=on,wait=off", *drive_args,
    ], stdout=log, stderr=subprocess.STDOUT) as guest:
        try:
            deadline = time.monotonic() + 120
            markers = ("committed parent=1 lease=1", "[FSTAB] boot apply complete",
                       "[TTY]  Login screen ready", "[SunlightOS] Phase 2.6 OK")
            while guest.poll() is None and time.monotonic() < deadline:
                if serial.exists() and all(marker in serial.read_text(errors="replace") for marker in markers):
                    break
                time.sleep(0.25)
            else:
                raise RuntimeError("guest did not reach all smoke-test markers")
            with socket.socket(socket.AF_UNIX) as connection, (work / "qmp.jsonl").open("w") as trace:
                connection.settimeout(5)
                connection.connect(str(monitor))
                with connection.makefile("rwb") as stream:
                    trace.write(stream.readline().decode())
                    for command in [
                        {"execute": "qmp_capabilities"},
                        {"execute": "human-monitor-command", "arguments": {"command-line": "sendkey shift-tab"}},
                        {"execute": "human-monitor-command", "arguments": {"command-line": "sendkey ret"}},
                    ]:
                        trace.write(json.dumps(command) + "\n")
                        stream.write(json.dumps(command).encode() + b"\n")
                        stream.flush()
                        while True:
                            line = stream.readline()
                            trace.write(line.decode())
                            result = json.loads(line)
                            if "event" not in result:
                                if "error" in result:
                                    raise RuntimeError(result)
                                break
                        time.sleep(0.35)
            if guest.wait(timeout=15) != 0:
                raise RuntimeError("QEMU exited unsuccessfully")
        finally:
            if guest.poll() is None:
                guest.terminate()
                guest.wait(timeout=10)
    output = serial.read_text(errors="replace")
    require_settled_shutdown(output)
    for name in ("boot", "other"):
        image = work / f"{name}.raw"
        with (work / f"{name}-fsck.log").open("wb") as log:
            subprocess.run(["fsck.fat", "-n", str(image)], stdout=log, stderr=subprocess.STDOUT, check=True)
            subprocess.run(["cmp", str(work / f"{name}.before"), str(image)], stdout=log,
                           stderr=subprocess.STDOUT, check=True)
            if subprocess.check_output(["mtype", "-i", str(image), "::HELLO.TXT"]) != payload:
                raise RuntimeError(f"closed image payload mismatch: {name}")
            log.write(b"Byte comparison and fixture payload: PASS\n")
    print("PASS: guest-controlled ACPI poweroff and both closed-image checks")


if __name__ == "__main__":
    main()
