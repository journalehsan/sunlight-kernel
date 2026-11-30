"""Record the current /mnt admission boundary on two ordinary FAT boots."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import struct
import subprocess

from test_helios_git_history import GIT_SHA
from test_vfs_integrated_guest import run

INIT = "/bin/git init -b main /mnt/git-repo"


class Persistent:
    qemu_options = ["-accel", "kvm", "-cpu", "host"]
    session_after_shared = True
    typing_timing = (40, 0.08)

    def __init__(self, hash_binary, prior, edit):
        self.hash_binary = hash_binary
        self.prior = prior
        self.edit = edit

    def boot(self, work, read, guest, started):
        pass

    def seed(self, work, image, setup):
        if self.prior:
            assert digest(image) == digest(self.prior / "aux.raw")
            (work / "aux-before.sha256").write_text(digest(image) + "\n")
            return
        setup("mcopy", "-i", str(image), str(self.hash_binary), "::hash")
        probes = [("fatnat", ["-DNATIVE"]), ("fatlin", [])]
        if self.edit:
            probes.append(("fatedit", ["-DEDIT"]))
        for name, flags in probes:
            binary = work / name
            setup("cc", "-Wall", "-Wextra", "-Werror", "-Os", "-static", "-nostdlib",
                  "-no-pie", "-fno-stack-protector", *flags, "tools/tests/helios-git-fat.c",
                  "-o", str(binary))
            if "-DNATIVE" not in flags:
                setup("bash", "tools/stamp_helios_elf.sh", str(binary))
            setup("mcopy", "-i", str(image), str(binary), f"::{name}")
        for name, timestamp, payload in (("fatbase", 1796083200, b"first version\n"),
                                         ("fatlater", 1796083202, b"other version\n")):
            path = work / name
            path.write_bytes(payload)
            os.utime(path, (timestamp, timestamp))
            setup("mcopy", "-m", "-i", str(image), str(path), f"::{name}")
        (work / "aux-before.sha256").write_text(digest(image) + "\n")

    def session(self, work, read, guest, started, login_started, command):
        rows = {}
        commands = ["/mnt/hash /bin/git", "/bin/git --version",
                    "/mnt/fatnat", "/mnt/fatlin", INIT]
        if self.edit:
            commands.append("/mnt/fatedit")
        for cmd in commands:
            offset = len(read())
            try:
                command(cmd)
            except RuntimeError as error:
                print(error, flush=True)
            pattern = re.escape(cmd + " -> ")
            log = read()[offset:]
            status = re.search(r"\[TTY\]  exit: " + pattern + r"(\d+)", log)
            output = re.search(r"\[TTY\]  cmd: " + pattern + r"(.*)", log)
            rows[cmd] = dict(exit=int(status[1]) if status else None,
                             output=output[1] if output else None)
            (work / "commands.json").write_text(json.dumps(rows, indent=2) + "\n")


def digest(path):
    with path.open("rb") as image:
        return hashlib.file_digest(image, "sha256").hexdigest()


def verify(work, edit=False):
    image = work / "aux.raw"
    if not edit:
        assert digest(image) == (work / "aux-before.sha256").read_text().strip()
    rows = json.loads((work / "commands.json").read_text())
    assert rows["/mnt/hash /bin/git"] == dict(exit=0, output=GIT_SHA + r"\n")
    assert rows["/bin/git --version"] == dict(exit=0, output=r"git version 2.56.1\n")
    assert rows[INIT]["exit"] == 128 and "Read-only file system" in rows[INIT]["output"]
    def fields(command):
        assert rows[command]["exit"] == 0
        return [int(field, 16) for field in rows[command]["output"].removesuffix(r"\n").split()]

    native = fields("/mnt/fatnat")
    helios = fields("/mnt/fatlin")
    file_stat = [14, 0o100755, 0, 0]
    directory_stat = [0, 0o40755, 0, 0]
    expected = file_stat * 3 + directory_stat
    assert native[:16] == expected and native[16:] == [-5, -9]
    assert [value for index, value in enumerate(helios[:20]) if index % 5 != 4] == expected
    assert helios[4] != helios[9]
    assert helios[20:22] == [-30, -30] and helios[22] >= 0
    assert helios[23:] == [-30, -30, -30, -30, -38, -38, -38]
    disk = image.read_bytes()
    times = []
    first = b"edit3 version\n" if edit else b"first version\n"
    for name, payload in (("fatbase", first), ("fatlater", b"other version\n")):
        assert subprocess.check_output(["mtype", "-i", str(image), f"::{name}"]) == payload
        short = name.upper().encode().ljust(11)
        offset = disk.index(short)
        assert offset % 32 == 0
        times.append(struct.unpack_from("<HH", disk, offset + 22))
    assert times[0][1] == times[1][1] and times[1][0] == times[0][0] + 1
    (work / "fat-times.json").write_text(json.dumps(times) + "\n")
    if edit:
        evidence = fields("/mnt/fatedit")
        assert len(evidence) == 18
        for index in (0, 5, 10):
            assert evidence[index:index + 4] == file_stat
        first, same, next_bucket = [value // 2_000_000_000 for value in evidence[15:]]
        assert first == same and next_bucket == same + 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("hash_binary", type=Path)
    parser.add_argument("--edit-probe", action="store_true")
    args = parser.parse_args()
    args.work.mkdir()
    first = args.work.absolute() / "boot1"
    for stage in ((1,) if args.edit_probe else (1, 2)):
        work = args.work.absolute() / f"boot{stage}"
        prior = first if stage == 2 else None
        run(args.elf, work, 1, False, supported_state=True, prior_images=prior,
            measurements=Persistent(args.hash_binary, prior, args.edit_probe))
        verify(work, args.edit_probe)
        print(f"PASS boot {stage}: admission denial and closed FAT evidence verified", flush=True)


if __name__ == "__main__":
    main()
