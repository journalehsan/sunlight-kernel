"""Exercise a fresh private FAT repository, then replay its closed image."""

import argparse
import json
from pathlib import Path
import re
import subprocess

from test_helios_git_authorized_storage import PrivateWorkspace, digest
from test_helios_git_history import GIT_SHA
from test_vfs_integrated_guest import run

REPO = "/mnt/work/qual"
EXPECTED_PATCH = (
    r"diff --git a/sample b/sample\nindex 3e75765..e1cbfb1 100644\n"
    r"--- a/sample\n+++ b/sample\n@@ -1 +1 @@\n-new\n+read only\n"
)


class Qualification(PrivateWorkspace):
    def __init__(self, work, hash_binary, prior, cpus):
        super().__init__(work, hash_binary, prior)
        self.qemu_options = ["-accel", f"tcg,thread={'single' if cpus == 1 else 'multi'}"]

    def session(self, work, read, guest, started, login_started, command):
        rows = []

        def record(cmd, expected=None):
            row = {"command": cmd}
            rows.append(row)
            try:
                row["output"] = command(cmd, expected)
                return row["output"]
            except RuntimeError as error:
                row["error"] = str(error)
                raise
            finally:
                (work / "commands.json").write_text(json.dumps(rows, indent=2) + "\n")

        def git(args, expected=None):
            return record(f"/bin/git --no-pager -C {REPO} {args}", expected)

        def snapshot():
            return {key: git(args) for key, args in {
                "head": "rev-parse HEAD", "branch": "symbolic-ref HEAD",
                "feature": "rev-parse feature", "index": "ls-files --stage",
                "tree": "show -s --format=%T HEAD", "blob": "rev-parse HEAD:sample",
                "history": "rev-list --all --count",
            }.items()}

        try:
            record("/state/hash /bin/git", re.escape(GIT_SHA + r"\n"))
            record("/bin/git --version", r"^git version 2\.56\.1\\n$")
            if not self.prior:
                record("/state/probe10n", "storage PASS")
                record("/state/probe10h", "storage PASS")
                record(f"/bin/git init -b main {REPO}")
                git("config user.name Tester")
                git("config user.email tester@localhost")
                record(f"cp /mnt/work/n10/final {REPO}/sample")
                git("add sample")
                git("commit -qm initial")
                git("switch -c feature")
                record(f"cp /mnt/work/readonly {REPO}/sample")
                assert git("diff --no-color -- sample") == EXPECTED_PATCH
                git("add sample")
                assert git("diff --cached --no-color -- sample") == EXPECTED_PATCH
                git("commit -qm feature")
                for branch, content in (("main", "new"), ("feature", "read only"),
                                        ("main", "new")):
                    git(f"switch {branch}")
                    record(f"cat {REPO}/sample", "^" + re.escape(content + r"\n") + "$")
                    git("status --porcelain", r"^<empty>$")
                record(f"cp /mnt/work/readonly {REPO}/second")
                git("add second")
                git("commit -qm main")
            else:
                assert snapshot() == json.loads((self.prior / "snapshot.json").read_text())
                record(f"cat {REPO}/sample", r"^new\\n$")
                record(f"cat {REPO}/second", r"^read only\\n$")
                git("status --porcelain", r"^<empty>$")
                record(f"cp /mnt/work/n10/final {REPO}/reboot")
                git("add reboot")
                git("commit -qm reboot")
            git("status --porcelain", r"^<empty>$")
            values = snapshot()
            assert values["history"] == (r"4\n" if self.prior else r"3\n")
            (work / "snapshot.json").write_text(json.dumps(values, indent=2) + "\n")
        except (AssertionError, RuntimeError) as error:
            self.error = error


def inspect(work, prior):
    image = work / "workspace.fat"
    subprocess.run(["mcopy", "-s", "-i", str(image), "::/qual", str(work)], check=True)
    repo = work / "qual"
    with (work / "git-fsck.log").open("wb") as log:
        subprocess.run(["git", "-C", str(repo), "fsck", "--full", "--strict"],
                       stdout=log, stderr=subprocess.STDOUT, check=True)
    assert not list((repo / ".git").rglob("*.lock"))
    values = json.loads((work / "snapshot.json").read_text())

    def git(*args):
        return subprocess.check_output(["git", "-C", str(repo), *args], text=True)

    assert git("rev-parse", "HEAD", "feature", "HEAD^{tree}", "HEAD:sample").splitlines() == [
        values[key].removesuffix(r"\n") for key in ("head", "feature", "tree", "blob")]
    assert git("symbolic-ref", "HEAD").strip() == "refs/heads/main"
    assert git("ls-files", "--stage").replace("\t", r"\t").replace("\n", r"\n") == values["index"]
    assert git("show", "feature:sample") == "read only\n"
    assert (repo / "sample").read_bytes() == b"new\n"
    assert (repo / "second").read_bytes() == b"read only\n"
    if prior:
        before = json.loads((prior / "snapshot.json").read_text())
        assert git("rev-parse", "HEAD^").strip() == before["head"].removesuffix(r"\n")
        assert values["feature"] == before["feature"]
        assert (repo / "reboot").read_bytes() == b"new\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("hash_binary", type=Path)
    parser.add_argument("--cpus", type=int, choices=(1, 2, 4), default=1)
    args = parser.parse_args()
    assert digest(Path("target/git-helios/git")) == GIT_SHA
    args.work.mkdir()
    prior = None
    for stage in (1, 2):
        work = args.work.absolute() / f"boot{stage}"
        workload = Qualification(work, args.hash_binary, prior, args.cpus)
        run(args.elf, work, args.cpus, False, login_shutdown_only=True, supported_state=True,
            prior_images=prior, replay_state=True, measurements=workload)
        if workload.error:
            raise workload.error
        inspect(work, prior)
        prior = work


if __name__ == "__main__":
    main()
