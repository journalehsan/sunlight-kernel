#!/usr/bin/env python3
"""Run one matched tmpfs growth case in a fresh authenticated guest."""

import argparse
from pathlib import Path
import subprocess

from test_vfs_integrated_guest import run
from vfs_post_migration_baseline import Measurements


CASES = {"A": ("native",), "B": ("helios",),
         "C": ("native", "helios"), "D": ("helios", "native")}


class IsolatedGrowth(Measurements):
    def __init__(self, order):
        super().__init__(None, None, False, region_probe=True)
        self.order = order

    def seed(self, work, image, setup):
        lines = ["mkdir /state/users/0 || exit 11"]
        for name in self.order:
            binary = work / f"{name}.elf"
            flags = ["-DHELIOS"] if name == "helios" else []
            setup("cc", "-Wall", "-Wextra", "-Werror", "-O2", "-nostdlib",
                  "-static", "-no-pie", "-fno-stack-protector", "-Wl,--build-id=none",
                  '-DBENCH_DIR="/tmp"', "-DWRITE_BOUNDARY", "-DREGION_PROBE",
                  "-DISOLATED_GROWTH", *flags,
                  "tools/tests/vfs-baseline-bench.c", "-o", str(binary))
            if name == "helios":
                setup("bash", "tools/stamp_helios_elf.sh", str(binary))
            setup("mcopy", "-i", str(image), str(binary), f"::{binary.name}")
            lines.append(f"/mnt/{name}.elf > /state/users/0/{name}.csv")
        for name in self.order:
            lines.append(f"ls -l /tmp/{name}.dat")
        lines.append("rm " + " ".join(f"/tmp/{name}.dat" for name in self.order) + " || exit 12")
        lines.append("free")
        script = work / "measure.sh"
        script.write_text("\n".join(lines) + "\n")
        setup("mcopy", "-i", str(image), str(script), "::measure.sh")

    def session(self, work, read, guest, started, login_started, command):
        self.filesystem = True
        super().session(work, read, guest, started, login_started, command)
        if (work / "filesystem-error.txt").exists():
            raise RuntimeError((work / "filesystem-error.txt").read_text())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("case", choices=CASES)
    args = parser.parse_args()
    order = CASES[args.case]
    run(args.elf, args.work, 1, False, login_shutdown_only=True, supported_state=True,
        measurements=IsolatedGrowth(order))
    for name in order:
        subprocess.run(["mcopy", "-i", str(args.work / "state.raw"),
                        f"::users/0/{name}.csv", str(args.work / f"{name}.csv")],
                       check=True)


if __name__ == "__main__":
    main()
