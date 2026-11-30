"""Record the admission boundary and Git's chmod in an unchanged guest."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import time

from test_helios_git_history import GIT_SHA
from test_vfs_integrated_guest import run


class WorkspaceDiagnosis:
    typing_timing = (40, 0.08)
    session_after_shared = True

    def __init__(self, work, hash_binary):
        self.hash_binary = hash_binary
        self.qemu_options = ["-accel", "tcg,thread=single",
                             "-gdb", f"unix:{work}/gdb.sock,server=on,wait=off"]

    def boot(self, work, read, guest, started):
        pass

    def seed(self, work, image, setup):
        setup("mcopy", "-i", str(image), str(self.hash_binary), "::hash")
        (work / "fatbase").write_bytes(b"first version\n")
        setup("mcopy", "-i", str(image), str(work / "fatbase"), "::fatbase")
        setup("mcopy", "-i", str(image), str(work / "fatbase"), "::fatlater")
        for name, flags in (("fatnat", ["-DNATIVE"]), ("fatlin", [])):
            binary = work / name
            setup("cc", "-Wall", "-Wextra", "-Werror", "-Os", "-static", "-nostdlib",
                  "-no-pie", "-fno-stack-protector", *flags,
                  "tools/tests/helios-git-fat.c", "-o", str(binary))
            if not flags:
                setup("bash", "tools/stamp_helios_elf.sh", str(binary))
            setup("mcopy", "-i", str(image), str(binary), f"::{name}")

    def session(self, work, read, guest, started, login_started, command):
        rows = {}

        def record(cmd, expected=None, failure=None):
            try:
                rows[cmd] = command(cmd, expected)
            except RuntimeError as error:
                rows[cmd] = str(error)
                if not failure or not re.search(failure, str(error)):
                    raise
            finally:
                (work / "commands.json").write_text(json.dumps(rows, indent=2) + "\n")
            if failure and not re.search(failure, rows[cmd]):
                raise RuntimeError(f"Expected {failure!r}: {rows[cmd]}")
            return rows[cmd]

        record("/mnt/hash /bin/git", "^" + re.escape(GIT_SHA + r"\n") + "$")
        record("/bin/git --version", r"^git version 2\.56\.1\\n$")
        native = record("/mnt/fatnat").removesuffix(r"\n").split()
        helios = record("/mnt/fatlin").removesuffix(r"\n").split()
        for values, stride in ((native, 4), (helios, 5)):
            assert [int(values[pos * stride + 1], 16) for pos in range(4)] == [
                0o100755, 0o100755, 0o100755, 0o40755]
        assert [int(value, 16) for value in helios[20:22]] == [-30, -30]
        record("/bin/git init -b main /mnt/g9",
               failure=r"exit 128: .*Read-only file system")

        script = work / "chmod.gdb"
        script.write_text(f"""set pagination off
set confirm off
target remote {work}/gdb.sock
set $returns = 0
hbreak *0x7238bb
commands
silent
printf "CHMOD syscall=%ld mode=0%lo path=%s\\n", $rax, $rsi, (char *)$rdi
disable 1
continue
end
hbreak *0x7238bd
commands
silent
printf "CHMOD result=%ld\\n", $rax
set $returns = $returns + 1
if $returns == 2
  detach
  quit
end
enable 1
continue
end
echo CHMOD trace ready\\n
continue
""")
        log = work / "chmod.log"
        with log.open("wb") as output, subprocess.Popen(
            ["gdb", "-nx", "-batch", "-x", str(script)],
            stdout=output, stderr=subprocess.STDOUT,
        ) as debugger:
            try:
                deadline = time.monotonic() + 15
                while "CHMOD trace ready" not in log.read_text():
                    if debugger.poll() is not None or time.monotonic() >= deadline:
                        raise RuntimeError("GDB breakpoint setup failed")
                    time.sleep(0.1)
                record("/bin/git init -b main /state/users/0/g9",
                       failure=r"exit 128: .*config\.lock failed: Permission denied")
                if debugger.wait(timeout=15):
                    raise RuntimeError("GDB trace failed")
            finally:
                if debugger.poll() is None:
                    debugger.terminate()
        trace = log.read_text()
        assert re.findall(r"^CHMOD syscall=90 mode=(\S+) path=(\S+)$", trace, re.M) == [
            ("0100700", "/state/users/0/g9/.git/config"),
            ("0600", "/state/users/0/g9/.git/config.lock")]
        assert re.findall(r"^CHMOD result=(-?\d+)$", trace, re.M) == ["-13", "-13"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("hash_binary", type=Path)
    args = parser.parse_args()
    with Path("target/git-helios/git").open("rb") as payload:
        assert hashlib.file_digest(payload, "sha256").hexdigest() == GIT_SHA
    work = args.work.absolute()
    run(args.elf, work, 1, False, supported_state=True,
        measurements=WorkspaceDiagnosis(work, args.hash_binary))
    initial = subprocess.check_output(
        ["mtype", "-i", str(work / "state.raw"), "::/users/0/g9/.git/config"])
    assert initial == b"[core]\n\trepositoryformatversion = 0\n"
    assert subprocess.run(["mdir", "-i", str(work / "aux.raw"), "::/g9"],
                          capture_output=True).returncode != 0
    (work / "closed-config").write_bytes(initial)


if __name__ == "__main__":
    main()
