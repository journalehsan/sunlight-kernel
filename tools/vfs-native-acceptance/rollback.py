import argparse
from pathlib import Path
import subprocess

from accounting import check
from test_vfs_integrated_guest import run
from vfs_post_migration_baseline import Measurements

root = Path("target/vfs-c2k8c5")
fixtures = Path(__file__).parent
parser = argparse.ArgumentParser(description="Run the Native rollback qualification.")
parser.add_argument("run_name")
parser.add_argument("--ipc", action="store_true", help="use the supplemental IPC diagnostic image")
args = parser.parse_args()
work = root / args.run_name

class Rollback(Measurements):
    def seed(self, work, image, setup):
        elf = work / "rollback.elf"
        setup("cc", "-Wall", "-Wextra", "-Werror", "-O2", "-nostdlib",
              "-static", "-no-pie", "-fno-stack-protector", "-Wl,--build-id=none",
              str(fixtures / "rollback.c"), "-o", str(elf))
        setup("mcopy", "-i", str(image), str(elf), "::rollback.elf")

    def session(self, work, read, guest, started, login_started, command):
        command("/mnt/rollback.elf", timeout=240)
        assert "[C2K8C5] native rollback verified" in read()

run(root / ("ipc.elf" if args.ipc else "diagnostic.elf"), work, 1, False, login_shutdown_only=True,
    supported_state=True, measurements=Rollback(None, None, False))
assert subprocess.check_output(["mtype", "-i", str(work / "aux.raw"),
                                "::rollback.elf"]) == (work / "rollback.elf").read_bytes()
check(work, "rollback", require_extended_ipc=args.ipc)
