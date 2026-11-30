"""Run the Git permission milestone on fresh integrated guest volumes."""
import argparse
import json
from pathlib import Path
import re

from test_vfs_integrated_guest import run
from vfs_post_migration_baseline import Measurements


class Permissions(Measurements):
    def seed(self, work, image, setup):
        setup("mcopy", "-i", str(image), str(self.hash_tool), "::hash")
        for name, flags in (("perm", []), ("owner", ["-DNATIVE"])):
            binary = work / name
            setup("cc", "-Os", "-static", "-nostdlib", "-no-pie", "-fno-stack-protector",
                  *flags, "tools/tests/helios-chmod.c", "-o", str(binary))
            if not flags:
                setup("bash", "tools/stamp_helios_elf.sh", str(binary))
            setup("mcopy", "-i", str(image), str(binary), "::" + name)
        data = work / "sample"
        data.write_bytes(b"SunlightOS Git permission fixture\n")
        setup("mcopy", "-i", str(image), str(data), "::sample")

    def session(self, work, read, guest, started, login_started, command):
        self.observe(work, read, guest, started, ("authenticated_shell",), 40)
        rows = {}

        def record(cmd):
            offset = len(read())
            try:
                command(cmd)
            except RuntimeError as error:
                print(str(error), flush=True)
            section = read()[offset:]
            prefix = re.escape(cmd) + " -> "
            status = re.search(r"\[TTY\]  exit: " + prefix + r"(\d+)", section)
            output = re.search(r"\[TTY\]  cmd: " + prefix + "(.*)", section)
            entry = {"exit": int(status[1]) if status else None,
                     "output": output[1] if output else None}
            rows.setdefault(cmd, []).append(entry)
            (work / "commands.json").write_text(json.dumps(rows, indent=2))
            return entry["exit"] == 0

        record("/mnt/hash /bin/git")
        record("/bin/git --version")
        initialized = record("/bin/git init /tmp/gbase")
        status = record("/bin/git --no-pager -C /tmp/gbase status --porcelain")
        for cmd in ("ls -a /tmp/gbase/.git", "cat /tmp/gbase/.git/HEAD",
                    "cat /tmp/gbase/.git/config", "stat /tmp/gbase/.git/objects",
                    "stat /tmp/gbase/.git/refs", "stat /tmp/gbase/.git/config.lock",
                    "stat /tmp/gbase/.git/HEAD.lock"):
            record(cmd)
        if initialized and status:
            for cmd in ("/bin/git -C /tmp/gbase config user.name Tester",
                        "/bin/git -C /tmp/gbase config user.email tester.example",
                        "cp /mnt/sample /tmp/gbase/sample",
                        "/bin/git -C /tmp/gbase add sample",
                        "/bin/git --no-pager -C /tmp/gbase status --porcelain"):
                if not record(cmd):
                    break
        for cmd in ("/mnt/perm", "/mnt/owner", "stat /tmp/perm/data"):
            record(cmd)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("elf", "output", "hash_tool"):
        parser.add_argument(arg, type=Path)
    args = parser.parse_args()
    runner = Permissions(None, None, False)
    runner.hash_tool = args.hash_tool
    runner.qemu_options = ["-accel", "kvm", "-cpu", "host"]
    run(args.elf, args.output.resolve(), 1, False, supported_state=True, measurements=runner)
    rows = json.loads((args.output / "commands.json").read_text())
    for command in ("/mnt/hash /bin/git", "/bin/git --version", "/mnt/perm", "/mnt/owner"):
        if rows[command][0]["exit"] != 0:
            raise SystemExit(f"qualification failed: {command}")
    if rows["/mnt/hash /bin/git"][0]["output"] != (
        "1df52e733ac5a90d5040f053644c94a5b0d45991455c7368460aabf4a6e9bf6d" + r"\n"
    ) or "Mode: 0o644" not in rows["stat /tmp/perm/data"][0]["output"]:
        raise SystemExit("guest digest or final mode mismatch")
