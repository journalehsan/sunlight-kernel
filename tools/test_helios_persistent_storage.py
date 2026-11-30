"""Qualify an ordinary UID-scoped persistent workspace and Git reboot."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import time

from test_helios_git_history import GIT_SHA
from test_vfs_integrated_guest import run

REPO = "/state/users/0/g8"


def digest(path):
    with path.open("rb") as image:
        return hashlib.file_digest(image, "sha256").hexdigest()


class Workspace:
    session_after_shared = True
    typing_timing = (40, 0.08)

    def __init__(self, hash_binary, prior, tcg):
        self.hash_binary = hash_binary
        self.prior = prior
        self.error = None
        self.qemu_options = ["-accel", "tcg,thread=single"] if tcg else [
            "-accel", "kvm", "-cpu", "host"]

    def boot(self, work, read, guest, started):
        pass

    def seed(self, work, image, setup):
        if self.prior:
            assert digest(work / "state.raw") == digest(self.prior / "state.raw")
            (work / "state-before.sha256").write_text(digest(work / "state.raw") + "\n")
            return
        setup("mcopy", "-i", str(image), str(self.hash_binary), "::hash")
        for name, flags in (("store8n", ["-DNATIVE"]), ("store8h", [])):
            binary = work / name
            setup("cc", "-Wall", "-Wextra", "-Werror", "-Os", "-nostdlib",
                  "-static", "-no-pie", "-fno-stack-protector", *flags,
                  "tools/tests/helios-persistent-storage.c", "-o", str(binary))
            if not flags:
                setup("bash", "tools/stamp_helios_elf.sh", str(binary))
            setup("mcopy", "-i", str(image), str(binary), f"::{name}")

    def session(self, work, read, guest, started, login_started, command):
        rows = {}

        def record(cmd, expected=None):
            offset = len(read())
            try:
                output = command(cmd, expected)
            except RuntimeError as error:
                rows[cmd] = str(error)
                prefix = re.escape(cmd + " -> ")
                rows[cmd + " serial"] = [
                    line for line in read()[offset:].splitlines() if re.search(prefix, line)]
                raise
            else:
                rows[cmd] = output
                return output
            finally:
                (work / "commands.json").write_text(json.dumps(rows, indent=2) + "\n")

        def git(args, expected=None):
            return record(f"/bin/git --no-pager -C {REPO} {args}", expected)

        def head():
            return git("rev-parse HEAD", r"^[0-9a-f]{40}\\n$")[:40]

        try:
            record("/mnt/hash /bin/git", re.escape(GIT_SHA + r"\n"))
            record("/bin/git --version", r"^git version 2\.56\.1\\n$")
            if not self.prior:
                for probe, directory in (("store8n", "n8"), ("store8h", "h8")):
                    record(f"/mnt/{probe}", r"storage PASS")
                    record(f"ls /state/users/0/{directory}", r"(?i)final")
                record(f"/bin/git init -b main {REPO}")
                for key, value in (("user.name", "Tester"), ("user.email", "tester@localhost"),
                                   ("core.filemode", "false"), ("core.ignorecase", "true")):
                    git(f"config --local {key} {value}")
                record(f"echo original > {REPO}/sample")
                git("add sample")
                git("status --porcelain", r"^A  sample\\n$")
                git("diff --cached", r"\+original")
                git("commit -qm initial")
                initial = head()
                git("status --porcelain", r"^<empty>$")
                time.sleep(2.1)
                record(f"echo modified > {REPO}/sample")
                git("status --porcelain", r"^ M sample\\n$")
                git("diff", r"\+modified")
                git("add sample")
                git("commit -qm second")
                second = head()
                git("switch -c feature")
                record(f"echo feature > {REPO}/sample")
                git("add sample")
                git("commit -qm feature")
                feature = head()
                git("switch main")
                record(f"cat {REPO}/sample", r"^modified\\n$")
                git("status --porcelain", r"^<empty>$")
                (work / "ids.json").write_text(json.dumps([initial, second, feature]) + "\n")
            else:
                for directory in ("n8", "h8"):
                    record(f"cat /state/users/0/{directory}/final", r"^new\\n$")
                    record(f"ls /state/users/0/{directory}", r"^final\\n$")
                if not (self.prior / "ids.json").exists():
                    return
                initial, second, feature = json.loads((self.prior / "ids.json").read_text())
                assert head() == second
                git("rev-parse HEAD^", re.escape(initial + r"\n"))
                git("rev-parse feature", re.escape(feature + r"\n"))
                git("status --porcelain", r"^<empty>$")
                record(f"cat {REPO}/sample", r"^modified\\n$")
                record(f"echo recovered > {REPO}/sample")
                git("add sample")
                git("commit -qm recovered")
                (work / "ids.json").write_text(json.dumps([initial, second, feature, head()]) + "\n")
        except (AssertionError, RuntimeError) as error:
            self.error = error


def verify_files(work):
    image = work / "state.raw"
    timestamps = {}
    for directory in ("n8", "h8"):
        copy = work / f"{directory}-final"
        subprocess.run(["mcopy", "-m", "-o", "-i", str(image), f"::/users/0/{directory}/final",
                        str(copy)], env=os.environ | {"TZ": "UTC"}, check=True)
        assert copy.read_bytes() == b"new\n"
        timestamps[directory] = copy.stat().st_mtime_ns
        assert timestamps[directory] > 0 and timestamps[directory] % 2_000_000_000 == 0
    (work / "closed-timestamps.json").write_text(json.dumps(timestamps, indent=2) + "\n")
    return timestamps


def verify_git(work, expected):
    image = work / "state.raw"
    subprocess.run(["mcopy", "-s", "-i", str(image), "::/users/0/g8", str(work)], check=True)
    repo = work / "g8"
    assert (repo / "sample").read_bytes() == expected
    ids = json.loads((work / "ids.json").read_text())
    assert (repo / ".git/refs/heads/main").read_text().strip() == ids[-1 if len(ids) == 4 else 1]
    assert (repo / ".git/refs/heads/feature").read_text().strip() == ids[2]
    assert (repo / ".git/index").read_bytes().startswith(b"DIRC")
    assert not list((repo / ".git").rglob("*.lock"))
    with (work / "git-fsck.log").open("wb") as log:
        subprocess.run(["git", "-C", str(repo), "fsck", "--full", "--strict"],
                       stdout=log, stderr=subprocess.STDOUT, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("hash_binary", type=Path)
    parser.add_argument("--tcg", action="store_true")
    parser.add_argument("--replay-state-from", type=Path,
                        help="boot a copy of a closed first stage, even if Git was blocked")
    args = parser.parse_args()
    args.work.mkdir()
    first = args.replay_state_from or args.work.absolute() / "boot1"
    first_error = None
    first_timestamps = verify_files(first) if args.replay_state_from else None
    stages = ((2, b"recovered\n"),) if args.replay_state_from else (
        (1, b"modified\n"), (2, b"recovered\n"))
    for stage, expected in stages:
        work = args.work.absolute() / f"boot{stage}"
        prior = first if stage == 2 else None
        workload = Workspace(args.hash_binary, prior, args.tcg)
        run(args.elf, work, 1, False, supported_state=True, prior_images=prior,
            replay_state=True, measurements=workload)
        if workload.error is not None and stage == 2:
            raise workload.error
        timestamps = verify_files(work)
        if stage == 1:
            first_timestamps = timestamps
            first_error = workload.error
        else:
            assert timestamps == first_timestamps
        if (work / "ids.json").exists():
            verify_git(work, expected)
    if first_error is not None:
        raise first_error


if __name__ == "__main__":
    main()
