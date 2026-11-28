#!/usr/bin/env python3
"""Run the same compatbench ELF in matched Alpine and Sunlight QEMU guests."""

import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import select
import shlex
import shutil
import socket
import subprocess
import tempfile
import time

ISO = "alpine-virt-3.24.4-x86_64.iso"
BASE = "https://dl-cdn.alpinelinux.org/alpine/v3.24/releases/x86_64"
ALPINE_SHA256 = "157d353f8e54252cad2d9812a0d56bb7fa2231fc154a110e1d180d7480ef8b4f"
QEMU = "qemu-system-x86_64"
DEVICE = ["-device", "virtio-rng-pci,disable-modern=on",
          "-device", "qemu-xhci,id=xhci", "-device", "usb-mouse,bus=xhci.0"]


def check(*args, **kwargs):
    return subprocess.check_output(args, text=True, **kwargs)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def prepare_alpine(directory):
    directory.mkdir(parents=True, exist_ok=True)
    iso = directory / ISO
    if not iso.exists():
        partial = iso.with_suffix(".download")
        subprocess.run(["curl", "-fL", "--retry", "2", "-o", partial, f"{BASE}/{ISO}"],
                       check=True)
        partial.rename(iso)
    if digest(iso) != ALPINE_SHA256:
        raise ValueError(f"Official Alpine checksum mismatch for {iso}")
    for name in ("vmlinuz-virt", "initramfs-virt"):
        (directory / name).unlink(missing_ok=True)
        check("xorriso", "-osirrox", "on", "-indev", iso,
              "-extract", "/boot/" + name, directory / name,
              stderr=subprocess.STDOUT)
    return iso


def prepare_disk(binary, disk):
    # Match the disposable SUNSTATE volumes used by the Sunlight boot gate.
    with disk.open("wb") as stream:
        stream.truncate(64 * 1024 * 1024)
    check("mkfs.fat", "-F", "32", "-n", "SUNSTATE", disk)
    check("mmd", "-i", disk, "::/users", "::/users/0")
    fixture = disk.with_suffix(".txt")
    fixture.write_bytes(b"compatbench warm open fixture\n")
    check("mcopy", "-i", disk, binary, "::/users/0/bench")
    check("mcopy", "-i", disk, fixture, "::/users/0/fixture")
    return digest(binary)


def connect(path, deadline, process):
    connection = socket.socket(socket.AF_UNIX)
    try:
        while time.monotonic() < deadline and process.poll() is None:
            try:
                connection.connect(str(path))
                connection.settimeout(max(0.1, deadline - time.monotonic()))
                return connection
            except (FileNotFoundError, ConnectionRefusedError):
                time.sleep(0.1)
        raise TimeoutError(f"waiting for {path.name}")
    except BaseException:
        connection.close()
        raise


def wait_for(log, pattern, deadline, process, serial=None):
    while time.monotonic() < deadline and process.poll() is None:
        contents = log.read_text(errors="replace") if log.exists() else ""
        if match := re.search(pattern, contents):
            return match
        if serial is None:
            time.sleep(0.1)
        elif select.select([serial], [], [], 0.1)[0] and not serial.recv(65536):
            raise RuntimeError(f"serial console disconnected; see {log}")
    raise TimeoutError(f"waiting for {pattern!r}; see {log}")


def helios_command(path, line, log, deadline, process):
    with connect(path, deadline, process) as connection, connection.makefile("rwb") as qmp:
        qmp.readline()

        def request(command, **arguments):
            connection.settimeout(max(0.1, deadline - time.monotonic()))
            qmp.write(json.dumps({"execute": command, "arguments": arguments}).encode() + b"\n")
            qmp.flush()
            while reply := qmp.readline():
                result = json.loads(reply)
                if "error" in result:
                    raise RuntimeError(result["error"])
                if "return" in result:
                    return
            raise RuntimeError("QMP disconnected")

        def key(name):
            if time.monotonic() >= deadline:
                raise TimeoutError("sending Sunlight keyboard input")
            request("human-monitor-command", **{"command-line": f"sendkey {name} 30"})
            time.sleep(0.075)

        request("qmp_capabilities")
        wait_for(log, r"\[TTY\]  Login screen ready", deadline, process)
        wait_for(log, r"\[VFS\] FAT volume mounted at /state\b", deadline, process)
        time.sleep(4)
        for name in ("ret", "r", "o", "o", "t", "tab", "spc", "ret"):
            key(name)
        wait_for(log, r"\[TTY-IPC\] shell cap lookup succeeded", deadline, process)
        keys = {" ": "spc", "/": "slash", "-": "minus", ".": "dot"}
        for char in line:
            key(keys.get(char, char))
        key("ret")
        output = wait_for(log, rf"\[TTY\]  exit: {re.escape(line)} -> (\d+)", deadline, process)
        if output[1] != "0":
            raise RuntimeError(f"Sunlight command exited {output[1]}; see {log}")


def alpine_command(path, line, log, deadline, process):
    with connect(path, deadline, process) as connection:
        wait_for(log, r"login:", deadline, process, connection)
        connection.sendall(b"root\n")
        wait_for(log, r"~# \x1b\[6n", deadline, process, connection)
        connection.sendall(b"\x1b[1;1R")
        setup = ("mkdir -p /mnt/bench; modprobe vfat; "
                 "mount -t vfat /dev/vda /mnt/bench && "
                 "mount | busybox grep '/mnt/bench' && ")
        connection.sendall((setup + line + "; rc=$?; sync; echo BENCH_EXIT=$rc\n").encode())
        output = wait_for(log, r"BENCH_EXIT=(\d+)", deadline, process, connection)
        if output[1] != "0":
            raise RuntimeError(f"Alpine command exited {output[1]}; see {log}")


def guest(name, args, alpine_iso, source_disk, directory, sha):
    directory.mkdir()
    disk = directory / "fixture.img"
    shutil.copyfile(source_disk, disk)
    staged = directory / "binary.readback"
    check("mcopy", "-i", disk, "::/users/0/bench", staged)
    if digest(staged) != sha:
        raise ValueError(f"{name} deployed binary hash mismatch")
    staged.unlink()
    (directory / "deployed.sha256").write_text(sha + "  bench\n")
    log = directory / "serial.log"
    root = "/mnt/bench/users/0" if name == "alpine" else "/state/users/0"
    executable = f"{root}/bench" if name == "alpine" else args.helios_executable
    line = f"{executable} {root}/fixture fat32 {args.warmups} {args.samples} "
    line += " ".join(map(str, args.ops)) + f" {root}/report"
    with tempfile.TemporaryDirectory(prefix="compatbench-") as sockets:
        endpoint = Path(sockets) / name
        cmd = [QEMU, "-machine", args.machine, "-cpu", args.cpu, "-accel", args.accel,
               "-m", args.memory, "-smp", str(args.cpus), "-display", "none", "-nic", "none",
               *DEVICE, "-drive", f"file={disk},format=raw,if=none,id=bench,cache=directsync",
               "-device", "virtio-blk-pci,disable-modern=on,drive=bench",
               "-no-reboot", "-no-shutdown"]
        if name == "alpine":
            cmd += ["-cdrom", str(alpine_iso), "-kernel", str(alpine_iso.parent / "vmlinuz-virt"),
                    "-initrd", str(alpine_iso.parent / "initramfs-virt"), "-append",
                    "modules=loop,squashfs,sd-mod,usb-storage,virtio_pci,virtio_blk console=ttyS0,115200",
                    "-chardev", f"socket,id=console,path={endpoint},server=on,wait=on,logfile={log}",
                    "-serial", "chardev:console"]
        else:
            cmd += ["-boot", "d", "-cdrom", str(args.sunlight_iso), "-serial", f"file:{log}",
                    "-qmp", f"unix:{endpoint},server=on,wait=off"]
        (directory / "launch.sh").write_text(shlex.join(cmd) + "\n")
        (directory / "guest-command.txt").write_text(line + "\n")
        error = None
        with (directory / "qemu.log").open("w") as qemu_log:
            process = subprocess.Popen(cmd, stdout=qemu_log, stderr=subprocess.STDOUT)
            try:
                deadline = time.monotonic() + args.timeout
                drive = alpine_command if name == "alpine" else helios_command
                drive(endpoint, line, log, deadline, process)
            except (OSError, RuntimeError) as exc:
                error = str(exc)
            finally:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
        extracted = directory / "report.extracted"
        copied = subprocess.run(["mcopy", "-i", disk, "::/users/0/report", extracted],
                                capture_output=True)
        report = None
        # The TTY quotes backslashes and line breaks in captured foreground output.
        if log.exists():
            for match in re.finditer(r"COMPATBENCH_JSON (\{[^\r\n]*)", log.read_text(errors="replace")):
                payload = match[1].split(r"\n", 1)[0] if name == "helios" else match[1]
                if name == "helios":
                    payload = payload.replace(r"\\", "\\")
                try:
                    report = json.loads(payload)
                except json.JSONDecodeError:
                    pass
        if report is None and copied.returncode == 0:
            try:
                report = json.loads(extracted.read_text())
            except (UnicodeError, json.JSONDecodeError):
                error = error or "guest report was unreadable"
        if report is None:
            error = error or f"no report; see {log}"
        if error:
            (directory / "failure.txt").write_text(error + "\n")
            print(f"{name}: {error}", flush=True)
        if report is None:
            return False
        if report["binary_sha256"] != sha:
            raise ValueError(f"{name} guest binary hash mismatch")
        report["guest"] = name
        if error:
            report["host_error"] = error
        path = directory / "report.json"
        path.write_text(json.dumps(report, indent=2) + "\n")
        print(f"{name}: {path}", flush=True)
        return True


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("elf", type=Path)
    p.add_argument("sunlight_iso", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--alpine-cache", type=Path, default=Path("target/compatbench-alpine"))
    p.add_argument("--helios-executable", default="/bin/compatbench")
    p.add_argument("--machine", default="pc")
    p.add_argument("--cpu", default="qemu64")
    p.add_argument("--accel", choices=("kvm", "tcg"),
                   default="kvm" if os.access("/dev/kvm", os.R_OK | os.W_OK) else "tcg")
    p.add_argument("--cpus", type=int, default=2)
    p.add_argument("--memory", default="1024M")
    p.add_argument("--rounds", type=int, default=2)
    p.add_argument("--warmups", type=int, default=2)
    p.add_argument("--samples", type=int, default=5)
    p.add_argument("--ops", type=int, nargs=4, default=[1_500_000_000, 4_000_000, 250_000, 5_000])
    p.add_argument("--timeout", type=int, default=300)
    args = p.parse_args()
    if min(args.rounds, args.warmups, args.timeout, args.cpus, *args.ops) < 1 or args.samples < 3:
        p.error("counts must be positive and at least three samples are required")
    if not re.fullmatch(r"/[a-z0-9/.-]+", args.helios_executable):
        p.error("provide an absolute Helios executable path supported by the TTY runner")
    args.sunlight_iso = args.sunlight_iso.resolve(strict=True)
    elf = check("readelf", "-hlWd", args.elf, env={**os.environ, "LC_ALL": "C"})
    if ("INTERP" in elf or "(NEEDED)" in elf or
            not re.search(r"Machine:\s+Advanced Micro Devices X86-64", elf)):
        p.error("expected a static x86-64 ELF with no interpreter or shared-library dependencies")
    # Serialize compatbench runs on this host, including runs using different output directories.
    lock = Path(tempfile.gettempdir()) / f"compatbench-{os.getuid()}.lock"
    with lock.open("a") as stream:
        fcntl.flock(stream, fcntl.LOCK_EX)
        args.output = args.output.resolve()
        args.output.mkdir(parents=True)
        alpine_iso = prepare_alpine(args.alpine_cache.resolve())
        disk = args.output / "fixture.img"
        sha = prepare_disk(args.elf, disk)
        (args.output / "readelf.txt").write_text(elf)
        (args.output / "environment.json").write_text(json.dumps({
            "qemu": check(QEMU, "--version").splitlines()[0],
            "host": list(os.uname()),
            "machine": args.machine, "cpu": args.cpu, "vcpus": args.cpus,
            "ram": args.memory, "accelerator": args.accel, "timing_options": [],
            "alpine_url": f"{BASE}/{ISO}", "alpine_version": "3.24.4",
            "alpine_iso_sha256": ALPINE_SHA256, "sunlight_iso_sha256": digest(args.sunlight_iso),
            "binary_sha256": sha,
        }, indent=2) + "\n")
        reports = 0
        for index in range(args.rounds):
            order = ("alpine", "helios") if index % 2 == 0 else ("helios", "alpine")
            for name in order:
                reports += guest(name, args, alpine_iso, disk, args.output / f"r{index + 1}-{name}", sha)
        return 0 if reports == 2 * args.rounds else 1


if __name__ == "__main__":
    raise SystemExit(main())
