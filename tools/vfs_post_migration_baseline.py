#!/usr/bin/env python3
"""Measure existing guarded VFS boots and run compatbench on disposable FAT."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import time

from test_vfs_integrated_guest import run


MARKERS = {
    "kernel_entry": r"\[BOOT\] entering common kernel initialization",
    "kernel_initialization": r"\[PROC\] Entering scheduler",
    "vfs_registration": r"\[VFS-RPC\] authenticated registration status OK",
    "root_ready": r"\[init\] VFS namespace ready before service spawn",
    "mounts_ready": r"\[FSTAB\] boot apply complete",
    "base_services_spawned": r"\[init\] base service spawn pass complete",
    "login_ready": r"\[TTY\]  Login screen ready",
    "authenticated_shell": r"\[TTY-IPC\] shell cap lookup succeeded",
}


class Measurements:
    def __init__(self, firmware, benchmark, filesystem, bounded=None, embedded=False,
                 write_boundary=False, region_probe=False):
        self.qemu_options = ["-accel", "tcg"]
        if firmware:
            self.qemu_options += ["-bios", str(firmware)]
        self.benchmark = benchmark
        self.filesystem = filesystem
        self.bounded = bounded
        self.embedded = embedded
        self.write_boundary = write_boundary
        self.region_probe = region_probe
        self.times = {}

    def seed(self, work, image, setup):
        if self.filesystem:
            for name in ("native", "helios"):
                path = work / f"{name}.elf"
                flags = ["-DHELIOS"] if name == "helios" else []
                if self.bounded:
                    directory = "/tmp" if self.bounded == "tmpfs" else "/state/users/0"
                    flags += [f'-DBENCH_DIR="{directory}"']
                    flags += ["-DWRITE_BOUNDARY" if self.write_boundary or self.region_probe else "-DBOUNDED"]
                if self.region_probe:
                    flags += ["-DREGION_PROBE"]
                setup("cc", "-Wall", "-Wextra", "-Werror", "-O2", "-nostdlib", "-static",
                      "-no-pie", "-fno-stack-protector", "-Wl,--build-id=none",
                      *flags, "tools/tests/vfs-baseline-bench.c", "-o", str(path))
                if name == "helios":
                    setup("bash", "tools/stamp_helios_elf.sh", str(path))
                setup("mcopy", "-i", str(image), str(path), f"::{path.name}")
            script = work / "measure.sh"
            script.write_text(
                "mkdir /state/users/0 || exit 11\n"
                "/mnt/native.elf > /state/users/0/native.csv\n"
                "/mnt/helios.elf > /state/users/0/helios.csv\n"
                + ("rm /tmp/native.dat /tmp/helios.dat || exit 12\n"
                   "/mnt/reuse.elf > /state/users/0/reuse1.csv || exit 13\n"
                   "/mnt/reuse.elf > /state/users/0/reuse2.csv || exit 14\n"
                   "rm /tmp/native.dat || exit 15\n" if self.region_probe else "")
            )
            if self.region_probe:
                setup("cc", "-Wall", "-Wextra", "-Werror", "-O2", "-nostdlib", "-static",
                      "-no-pie", "-fno-stack-protector", "-Wl,--build-id=none",
                      '-DBENCH_DIR="/tmp"', "-DWRITE_BOUNDARY", "-DREGION_PROBE", "-DREUSE_PROBE",
                      "tools/tests/vfs-baseline-bench.c", "-o", str(work / "reuse.elf"))
                setup("mcopy", "-i", str(image), str(work / "reuse.elf"), "::reuse.elf")
            setup("mcopy", "-i", str(image), str(script), "::measure.sh")
        if not self.benchmark:
            return
        fixture = work / "fixture"
        fixture.write_text("compatbench warm open fixture\n")
        script = work / "bench.sh"
        executable = "/bin/compatbench" if self.embedded else "/mnt/bench"
        destination = "/state/users/0/report" if self.bounded else "/mnt/report"
        counts = "64 32" if self.bounded else "50000 10000"
        setup_directory = "mkdir /state/users/0 || exit 11\n" if self.bounded else ""
        script.write_text(
            f"{setup_directory}{executable} /mnt/fixture fat32 2 5 5000000 500000 "
            f"{counts} {destination}\n"
        )
        for source, name in ((self.benchmark, "bench"), (fixture, "fixture"), (script, "bench.sh")):
            setup("mcopy", "-i", str(image), str(source), f"::{name}")
        setup("mcopy", "-i", str(image), "::bench", str(work / "bench.readback"))
        if hashlib.sha256((work / "bench.readback").read_bytes()).digest() != hashlib.sha256(
            self.benchmark.read_bytes()
        ).digest():
            raise RuntimeError("Benchmark FAT readback hash mismatch")

    def observe(self, work, read, guest, started, required, timeout):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline and guest.poll() is None:
            contents = read()
            elapsed = time.monotonic() - started
            updated = False
            for name, pattern in MARKERS.items():
                if name not in self.times and re.search(pattern, contents):
                    self.times[name] = round(elapsed, 3)
                    updated = True
            if updated:
                (work / "boot-seconds.json").write_text(json.dumps(self.times, indent=2) + "\n")
            if all(name in self.times for name in required):
                return
            time.sleep(0.05)
        raise RuntimeError(f"Missing startup observations: {set(required) - self.times.keys()}")

    def boot(self, work, read, guest, started):
        self.observe(work, read, guest, started, ("login_ready", "base_services_spawned"), 120)

    def session(self, work, read, guest, started, login_started, command):
        self.observe(work, read, guest, started, ("authenticated_shell",), 30)
        self.times["login_input_start"] = round(login_started - started, 3)
        (work / "boot-seconds.json").write_text(json.dumps(self.times, indent=2) + "\n")
        memory = {}
        for milestone, delay in (("authenticated", 0), ("stabilized", 15)):
            time.sleep(delay)
            memory[milestone] = {}
            for probe in ("free", "freezram status"):
                try:
                    memory[milestone][probe] = command(probe, timeout=10)
                except RuntimeError as error:
                    memory[milestone][probe] = {"error": str(error)}
            (work / "memory.json").write_text(json.dumps(memory, indent=2) + "\n")
        if self.benchmark:
            try:
                command("/bin/sh /mnt/bench.sh", timeout=150)
            except RuntimeError as error:
                (work / "benchmark-error.txt").write_text(str(error) + "\n")
        if self.filesystem:
            try:
                command("/bin/sh /mnt/measure.sh", timeout=360 if self.region_probe else 150)
            except RuntimeError as error:
                (work / "filesystem-error.txt").write_text(str(error) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("--firmware", type=Path)
    parser.add_argument("--benchmark", type=Path)
    parser.add_argument("--filesystem", action="store_true")
    parser.add_argument("--bounded", choices=("fat", "tmpfs"))
    parser.add_argument("--embedded-benchmark", action="store_true")
    parser.add_argument("--write-boundary", action="store_true")
    parser.add_argument("--region-probe", action="store_true")
    parser.add_argument("--cpus", type=int, choices=(1, 2, 4), default=2)
    args = parser.parse_args()
    if args.write_boundary and not (args.filesystem and args.bounded):
        parser.error("--write-boundary requires --filesystem and --bounded")
    if args.region_probe and (not args.filesystem or args.bounded != "tmpfs" or args.write_boundary):
        parser.error("--region-probe requires --filesystem --bounded tmpfs")
    if args.embedded_benchmark:
        if not args.benchmark or (args.elf.read_bytes().find(args.benchmark.read_bytes()) < 0):
            parser.error("--embedded-benchmark requires the supplied benchmark ELF in the kernel")
    try:
        run(args.elf, args.work, args.cpus, False, login_shutdown_only=True, supported_state=True,
            measurements=Measurements(args.firmware, args.benchmark, args.filesystem,
                                      args.bounded, args.embedded_benchmark, args.write_boundary,
                                      args.region_probe))
    finally:
        outputs = [
            ("state.raw", "users/0/report", "benchmark-report.json") if args.bounded
            else ("aux.raw", "report", "benchmark-report.json")
        ] if args.benchmark else []
        if args.filesystem:
            names = ["native.csv", "helios.csv"]
            if args.region_probe:
                names += ["reuse1.csv", "reuse2.csv"]
            outputs.extend(("state.raw", "users/0/" + name, name) for name in names)
        if outputs and (args.work / "state.raw").exists():
            with (args.work / "benchmark-extract.log").open("wb") as log:
                for image, source, destination in outputs:
                    subprocess.run(["mcopy", "-i", str(args.work / image), "::" + source,
                                    str(args.work / destination)],
                                   stdout=log, stderr=subprocess.STDOUT, check=False)


if __name__ == "__main__":
    main()
