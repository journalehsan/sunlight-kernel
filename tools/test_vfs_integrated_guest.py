#!/usr/bin/env python3
"""Exercise the ordinary trusted-state ELF through its QMP login and shell."""

import argparse
import json
import pathlib
import re
import shlex
import shutil
import socket
import subprocess
import time

from test_vfs_persistent_kv import verify_records


def seed_workload(work, image, setup):
    for name, flags in (("NATIVE.ELF", []), ("HELIOS.ELF", ["-DHELIOS"])):
        path = work / name
        setup("cc", "-Wall", "-Wextra", "-Werror", "-Os", "-nostdlib", "-static",
              "-no-pie", "-fno-stack-protector", "-Wl,--build-id=none", "-DORDINARY",
              *flags, "tools/tests/vfs-shared-namespace.c", "-o", str(path))
        if flags:
            setup("bash", "tools/stamp_helios_elf.sh", str(path))
        setup("mcopy", "-i", str(image), str(path), f"::{name}")

    payloads = {
        "BTOP.CFG": b'use_fstab = False\nonly_physical = False\nshow_io_stat = False\n',
        "BTOP.SH": (
            b"mkdir /root/.config\n"
            b"mkdir /root/.config/btop\n"
            b"cp /mnt/BTOP.CFG /root/.config/btop/btop.conf || exit $?\n"
            b"cat /root/.config/btop/btop.conf\n"
        ),
        "GO.TXT": b"G",
        "RUN.SH": (
            b"mkdir /state/users/0 || exit 11\n"
            b"cd /state/users/0 || exit 15\n"
            b"echo native create\n"
            b"/mnt/NATIVE.ELF create || exit $?\n"
            b"echo helios update\n"
            b"/mnt/HELIOS.ELF < /mnt/GO.TXT > RESULT.TXT || exit $?\n"
            b"echo native readback\n"
            b"/mnt/NATIVE.ELF verify || exit $?\n"
        ),
    }
    for name, payload in payloads.items():
        path = work / name
        path.write_bytes(payload)
        setup("mcopy", "-i", str(image), str(path), f"::{name}")
    return payloads | {name: (work / name).read_bytes() for name in ("NATIVE.ELF", "HELIOS.ELF")}


def run(elf, work, cpus, poweroff_only, login_shutdown_only=False,
        supported_state=False, live_refresh=False, *, measurements=None, prior_images=None,
        replay_state=False):
    work.mkdir()
    iso = work / "guest.iso"
    drives = []
    images = {}
    integrated = not (poweroff_only or login_shutdown_only)
    failures = []
    with (work / "setup.log").open("wb") as log:
        def setup(*command):
            subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, check=True)

        setup("xorriso", "-indev", "target/sunlightos.iso", "-outdev", str(iso),
              "-map", str(elf), "/boot/sunlight-kernel.elf", "-boot_image", "any", "replay")
        setup("target/limine/bin/limine", "bios-install", str(iso))
        for slot, (name, label) in enumerate((("state", "SUNSTATE"), ("aux", "SUNAUX")), 10):
            image = images[name] = work / f"{name}.raw"
            if prior_images is None or (name == "state" and not replay_state):
                setup("mkfs.fat", "-F", "32", "-n", label, "-C", str(image), "65536")
            else:
                shutil.copyfile(prior_images / image.name, image)
            drives += ["-drive", f"file={image},format=raw,if=none,id={name},cache=writeback",
                       "-device", f"virtio-blk-pci,drive={name},disable-modern=on,addr={slot:#x}"]
        if integrated and prior_images is None:
            seeded = seed_workload(work, images["aux"], setup)
        if replay_state and prior_images and integrated:
            script = work / "RUN.SH"
            prior_script = subprocess.check_output(
                ["mtype", "-i", str(images["aux"]), "::RUN.SH"])
            script.write_bytes(prior_script.replace(b"mkdir /state/users/0 || exit 11\n", b""))
            setup("mcopy", "-o", "-i", str(images["aux"]), str(script), "::RUN.SH")
        if hasattr(measurements, "prepare_images"):
            measurements.prepare_images(work, images, setup)
        elif measurements:
            measurements.seed(work, images["aux"], setup)

    serial = work / "serial.log"
    monitor = work / "qmp.sock"

    def read():
        return serial.read_text(errors="replace") if serial.exists() else ""

    qemu = [
        "qemu-system-x86_64", "-m", "2048M", "-smp", str(cpus), "-cpu", "max",
        "-display", "none", "-no-reboot", "-nic", "none", "-boot", "d",
        "-cdrom", str(iso), "-serial", f"file:{serial}",
        "-qmp", f"unix:{monitor},server=on,wait=off", *drives,
    ]
    if measurements:
        qemu += measurements.qemu_options
        (work / "launch.sh").write_text(shlex.join(qemu) + "\n")
    started = time.monotonic()
    with (work / "qemu.log").open("wb") as log, subprocess.Popen(
        qemu, stdout=log, stderr=subprocess.STDOUT
    ) as guest:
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
            if measurements:
                measurements.boot(work, read, guest, started)
            wait(r"\[TTY\]  Login screen ready", 120)
            wait(r"\[SESSION-FOUNDATION\] SERVICE_READY PASS")
            wait(r"\[UAC\] Registered as 'uac'")
            wait(r"\[VFS-RPC\] authenticated registration status OK")
            wait(rf"Per-core work-stealing scheduler: {cpus} online core\(s\)")
            wait(r"\[SUNLIGHT-KV\] Registered as 'sunlight-kv'")
            namespace = wait(r"\[init\] VFS namespace ready before service spawn")
            state = wait(r"\[VFS-C2J1A-NATIVE\] committed parent=1 lease=\d+")
            auxiliary = wait(getattr(measurements, "auxiliary_marker",
                                     r"\[FSTAB\] automatic VirtIO mounted runtime=2 /mnt"))
            mounts = wait(r"\[FSTAB\] boot apply complete")
            services = wait(r"\[init\] base service spawn pass complete")
            if not namespace.start() < state.start() < auxiliary.start() < mounts.start() < services.start():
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

                    def key(name, hold_ms=100, interval=0.25):
                        request("human-monitor-command", **{"command-line": f"sendkey {name} {hold_ms}"})
                        time.sleep(interval)

                    def type_text(value):
                        keys = {" ": "spc", "/": "slash", "-": "minus", ".": "dot",
                                '"': "shift-apostrophe", "=": "equal",
                                ":": "shift-semicolon", "@": "shift-2",
                                "%": "shift-5", "\n": "ret"}
                        for character in value:
                            name = keys.get(character, "shift-" + character.lower()
                                            if character.isupper() else character)
                            key(name, *getattr(measurements, "typing_timing", (100, 0.25)))

                    def command(value, expected=None, quit_key=None, capture="btop",
                                while_running=None, timeout=45):
                        offset = len(read())
                        foreground = None
                        def foreground_exit():
                            return foreground and re.search(
                                rf"\[SCHED\] process_mark_finished pid={foreground} [^\n]+",
                                read()[offset:],
                            )

                        print(f"Running {value}", flush=True)
                        type_text(value + "\n")
                        try:
                            if quit_key:
                                foreground = wait(r"\[EXEC\] " + re.escape(value) + r" fg pid=(\d+)",
                                                  offset=offset)[1]
                                time.sleep(3)
                                request("screendump", filename=str(work / f"{capture}.ppm"))
                                if while_running:
                                    if foreground_exit():
                                        raise RuntimeError(f"{value}: exited before live observation")
                                    while_running(foreground)
                                    if foreground_exit():
                                        raise RuntimeError(f"{value}: exited during live observation")
                                if not foreground_exit():
                                    key(quit_key)
                            prefix = re.escape(value) + r" -> "
                            match = wait(r"\[TTY\]  exit: " + prefix + r"(\d+)",
                                         timeout=timeout, offset=offset)
                            output = re.search(r"\[TTY\]  cmd: " + prefix + r"(.*)", read()[offset:])
                            if match[1] != "0":
                                raise RuntimeError(f"{value}: exit {match[1]}: "
                                                   f"{output[1] if output else '<no output>'}")
                            if expected and (not output or not re.search(expected, output[1])):
                                raise RuntimeError(f"{value}: expected {expected!r}, got "
                                                   f"{output[1] if output else None!r}")
                        except RuntimeError as error:
                            if guest.poll() is None:
                                request("screendump", filename=str(work / f"command-failure-{offset}.ppm"))
                            if exit_event := foreground_exit():
                                raise RuntimeError(f"{value}: runtime exit: {exit_event[0]}") from error
                            raise
                        print(f"Passed {value}", flush=True)
                        return output[1] if output else ""

                    def inspect_mounts():
                        return command("storagectl mounts", r"protected=1 /state")

                    def protected_boot():
                        if "protected=1 /boot" not in inspect_mounts():
                            raise RuntimeError("Ordinary namespace lacks a protected /boot attachment")

                    def manual_storage():
                        mount = re.search(r"mount=(\d+) device=2 protected=0 /mnt", inspect_mounts())
                        if not mount:
                            raise RuntimeError("No ordinary auxiliary attachment at /mnt")
                        command(f"storagectl unmount {mount[1]}")
                        command("storagectl mount 2 /mnt")
                        remount = re.search(r"mount=(\d+) device=2 protected=0 /mnt", inspect_mounts())
                        if not remount or remount[1] == mount[1]:
                            raise RuntimeError("Manual attachment did not publish a new mount")
                        command(f"storagectl unmount {remount[1]}")
                        if " /mnt" in inspect_mounts():
                            raise RuntimeError("Manual attachment survived withdrawal")

                    def refresh_btop(pid):
                        offset = len(read())
                        key("ctrl-t")
                        wait(r"sunshell.*(?:registered|ready)|\[TTY-IPC\] shell cap lookup succeeded",
                             offset=offset)
                        try:
                            manual_storage()
                        finally:
                            key("ctrl-1")
                        time.sleep(4)
                        request("screendump", filename=str(work / "btop-live-withdrawn.ppm"))
                        print(f"Captured live withdrawal refresh for Btop pid={pid}", flush=True)

                    def check(name, run_check):
                        try:
                            run_check()
                        except RuntimeError as error:
                            failures.append(name)
                            print(f"FAIL {name}: {error}", flush=True)
                        else:
                            print(f"PASS {name}", flush=True)

                    request("qmp_capabilities")
                    time.sleep(4)
                    request("screendump", filename=str(work / "login-before.ppm"))
                    if poweroff_only:
                        key("shift-tab")
                        key("ret")
                    else:
                        login_started = time.monotonic()
                        key("ret")
                        time.sleep(1)
                        type_text("root")
                        for name in ("tab", "spc", "ret"):
                            key(name)
                        if measurements and not getattr(measurements, "session_after_shared", False):
                            measurements.session(work, read, guest, started, login_started, command)
                        time.sleep(2)
                        request("screendump", filename=str(work / "login-after.ppm"))
                        wait(r"\[TTY\]  Login success: root")
                        wait(r"\[TTY-IPC\] shell cap lookup succeeded")
                        if integrated:
                            def kv():
                                if not (replay_state and prior_images):
                                    command("sunlight-kvctl put public:c2k7c integrated", r"^OK\\n$")
                                command("sunlight-kvctl get public:c2k7c", r"^integrated\\n$")

                            check("persistent KV", kv)
                            check("independent Helios", lambda: command(
                                "/bin/hello-linux", "Hello from Linux musl on SunlightOS!"))
                            check("shared workload", lambda: command("/bin/sh /mnt/RUN.SH", "shared workload PASS"))
                            if getattr(measurements, "session_after_shared", False):
                                measurements.session(work, read, guest, started, login_started, command)
                            if hasattr(measurements, "after_shared"):
                                check("vectored writes", lambda: measurements.after_shared(command))
                            def btop_capacity():
                                print(command("/mnt/HELIOS.ELF observe", r"/mnt 512 \d+ \d+ \d+"), flush=True)
                                command("/bin/sh /mnt/BTOP.SH", r"use_fstab = False")
                                command("btop", quit_key="q",
                                        while_running=refresh_btop if live_refresh else None)

                            check("authenticated Btop capacity capture", btop_capacity)
                            if supported_state:
                                check("protected state attachment", inspect_mounts)
                            else:
                                check("protected boot attachment", protected_boot)
                            if not live_refresh:
                                check("StorageCtl attach and withdraw", manual_storage)
                            check("Btop after withdrawal", lambda: command(
                                "btop", quit_key="q", capture="btop-withdrawn"))
                        type_text("shutdown\n")
            if guest.wait(timeout=30):
                raise RuntimeError("Guest exited unsuccessfully")
            census = wait(r"\[VFS-SHUTDOWN\] pre-S5 descriptions=0 refs=0")
            settled = wait(r"\[VFS-SHUTDOWN\] settlement confirmed before ACPI S5")
            s5 = wait(r"\[ACPI\] Shutdown:")
            if not census.start() < settled.start() < s5.start():
                raise RuntimeError("ACPI S5 preceded final filesystem settlement")
            inventory = read()[census.end():settled.start()]
            parents = re.findall(
                r"\[VFS-SHUTDOWN\] pre-S5 parent=(\d+) status=Vacant committed=None "
                r"active_lease=false pending_blocks=0 transport_pending=false mapping_users=Some\(0\) "
                r"flush_pending=false retained_data=0 unresolved=false "
                r"retained_dma=(\d+) reclaimed_dma=(\d+)", inventory
            )
            if (inventory.count("[VFS-SHUTDOWN] pre-S5 parent=") != len(parents)
                    or sorted(parents) != [("1", "20480", "0"), ("2", "20480", "0")]):
                raise RuntimeError(f"Unexpected final parent inventory: {parents}")
            print("Confirmed ACPI S5, zero unresolved obligations, 40960 DMA bytes retained, "
                  "0 reclaimed", flush=True)
        finally:
            if guest.poll() is None:
                guest.terminate()
                try:
                    guest.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    guest.kill()
                    guest.wait()

    if hasattr(measurements, "closed_images"):
        images = measurements.closed_images(work, images)
    for name, image in images.items():
        with (work / f"{name}.fsck").open("wb") as log:
            subprocess.run(["fsck.fat", "-n", str(image)], stdout=log,
                           stderr=subprocess.STDOUT, check=True)
    if poweroff_only:
        print("Login-screen poweroff and closed FAT checks passed")
    elif login_shutdown_only:
        print("Authenticated shell, orderly shutdown and closed FAT checks passed")
    else:
        verify_records(images["state"], "kv.store", [(b"public:c2k7c", b"integrated")],
                       key_prefix=b"public:c2k7c")
        verify_records(images["state"], "broker.store", [])
        print("Exact closed state KV payload and FAT checks passed", flush=True)
        expected_state = {
            "SHARED.TXT": b"native+n+h",
            "RESULT.TXT": b"R",
        }
        for volume, prefix, expected_files in (("aux", "", seeded if prior_images is None else {}),
                                                ("state", "users/0/", expected_state)):
            for name, expected in expected_files.items():
                result = subprocess.run(["mtype", "-i", str(images[volume]), f"::{prefix}{name}"],
                                        capture_output=True)
                if result.returncode or result.stdout != expected:
                    failures.append(f"closed {volume} payload {prefix}{name}")
                else:
                    print(f"Exact closed {volume} payload {prefix}{name} passed", flush=True)
        if failures:
            raise RuntimeError(", ".join(failures))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--cpus", type=int, choices=(1, 2, 4), default=1)
    parser.add_argument("--supported-state", action="store_true",
                        help="qualify the supported single protected /state topology")
    parser.add_argument("--live-refresh", action="store_true",
                        help="withdraw the auxiliary mount from a second authenticated tab")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--poweroff-only", action="store_true")
    mode.add_argument("--login-shutdown-only", action="store_true")
    args = parser.parse_args()
    run(args.elf, args.work, args.cpus, args.poweroff_only, args.login_shutdown_only,
        args.supported_state, args.live_refresh)
