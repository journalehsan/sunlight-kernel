"""Qualify bounded service writev and local Git in the integrated login session."""
import argparse
import json
import re
import subprocess
from pathlib import Path
from test_helios_git_permissions import Permissions
from test_vfs_integrated_guest import run


class Vectors(Permissions):
    def seed(self, work, image, setup):
        super().seed(work, image, setup)
        binary = work / "vectors"
        setup("cc", "-Os", "-static", "-nostdlib", "-no-pie", "-fno-stack-protector",
              "-mno-sse", "tools/tests/helios-writev.c", "-o", str(binary))
        setup("bash", "tools/stamp_helios_elf.sh", str(binary))
        setup("mcopy", "-i", str(image), str(binary), "::vectors")

    def after_shared(self, command):
        command("/mnt/vectors")

    def session(self, work, read, guest, started, login_started, command):
        self.observe(work, read, guest, started, ("authenticated_shell",), 40)
        rows = []

        def record(cmd):
            offset = len(read())
            try:
                command(cmd)
            except RuntimeError:
                pass
            section = read()[offset:]
            prefix = re.escape(cmd) + " -> "
            status = re.search(r"\[TTY\]  exit: " + prefix + r"(\d+)", section)
            output = re.search(r"\[TTY\]  cmd: " + prefix + "(.*)", section)
            if not status or not output:
                raise RuntimeError(f"Missing terminal result for {cmd}")
            rows.append(dict(command=cmd, exit=int(status[1]), tty_preview=output[1]))
            (work / "commands.json").write_text(json.dumps(rows, indent=2))
            return rows[-1]

        digest = record("/mnt/hash /bin/git")
        if digest["exit"] or digest["tty_preview"] != (
            "1df52e733ac5a90d5040f053644c94a5b0d45991455c7368460aabf4a6e9bf6d" + r"\n"
        ):
            raise RuntimeError("Git identity mismatch")
        record("/bin/git --version")
        initialized = record("/bin/git init /tmp/gbase")
        status = record("/bin/git --no-pager -C /tmp/gbase status --porcelain")
        for cmd in ("ls -a /tmp/gbase/.git", "cat /tmp/gbase/.git/HEAD",
                    "cat /tmp/gbase/.git/config", "ls -a /tmp/gbase/.git/refs",
                    "ls -a /tmp/gbase/.git/objects", "stat /tmp/gbase/.git/config.lock",
                    "stat /tmp/gbase/.git/HEAD.lock"):
            record(cmd)
        if not initialized["exit"] and not status["exit"]:
            for cmd in ("/bin/git -C /tmp/gbase config user.name Tester",
                        "/bin/git -C /tmp/gbase config user.email tester@localhost",
                        "cp /mnt/sample /tmp/gbase/sample",
                        "/bin/git -C /tmp/gbase add sample",
                        "/bin/git --no-pager -C /tmp/gbase status --porcelain",
                        "/bin/git --no-pager -C /tmp/gbase diff --cached"):
                if record(cmd)["exit"]:
                    break
            for cmd in ("cat /tmp/gbase/sample", "cat /tmp/gbase/.git/config",
                        "stat /tmp/gbase/.git/index", "stat /tmp/gbase/.git/index.lock",
                        "ls -a /tmp/gbase/.git/objects"):
                record(cmd)
        for cmd in ("/mnt/perm", "/mnt/owner", "stat /tmp/perm/data"):
            if record(cmd)["exit"]:
                raise RuntimeError(cmd)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("elf", "output", "hash_tool"):
        parser.add_argument(arg, type=Path)
    args = parser.parse_args()
    runner = Vectors(None, None, False)
    runner.hash_tool = args.hash_tool
    runner.qemu_options = ["-accel", "kvm", "-cpu", "host"]
    run(args.elf, args.output.resolve(), 1, False, supported_state=True, measurements=runner)
    data = subprocess.check_output(["mtype", "-i", str(args.output / "state.raw"),
                                    "::users/0/VEC.BIN"])
    if data != b"a" + bytes(i % 97 for i in range(4095, 8190)) + b"a":
        raise RuntimeError("Closed FAT vectored payload mismatch")
    rows = json.loads((args.output / "commands.json").read_text())
    for row in rows:
        expected_exit = int(row["command"].startswith("stat ") and row["command"].endswith(".lock"))
        if row["exit"] != expected_exit:
            raise RuntimeError(f"Unexpected exit: {row}")
    porcelain = [row["tty_preview"] for row in rows if row["command"].endswith("status --porcelain")]
    if porcelain != ["<empty>", r"A  sample\n"]:
        raise RuntimeError(f"Unexpected porcelain: {porcelain}")
