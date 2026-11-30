"""Qualify local Git history in the ordinary authenticated Helios session."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import zlib

from test_helios_git_vectored import Vectors
from test_vfs_integrated_guest import run

GIT_SHA = "1df52e733ac5a90d5040f053644c94a5b0d45991455c7368460aabf4a6e9bf6d"
REPO = "/tmp/ghistory"
FIXTURES = (
    b"SunlightOS Git permission fixture\n",
    b"SunlightOS Git fixture for the second commit\n",
    b"SunlightOS Git fixture for the third commit on feature\n",
)
SUBJECTS = ("Initial commit", "Second commit", "Feature commit")


class History(Vectors):
    typing_timing = (40, 0.08)
    session_after_shared = True

    def seed(self, work, image, setup):
        super().seed(work, image, setup)
        for number, data in enumerate(FIXTURES[1:], 2):
            path = work / f"sample{number}"
            path.write_bytes(data)
            setup("mcopy", "-i", str(image), str(path), f"::sample{number}")

    def session(self, work, read, guest, started, login_started, command):
        self.observe(work, read, guest, started, ("authenticated_shell",), 40)
        self.rows = []
        self.history = []
        self.behavior_failures = []
        self.integrity_problem = None
        self.stage = "initialization"
        self.problem = None

        def record(cmd, expected=None, exit_code=0):
            offset = len(read())
            try:
                command(cmd, expected)
            except RuntimeError:
                pass
            section = read()[offset:]
            prefix = re.escape(cmd) + " -> "
            status = re.search(r"\[TTY\]  exit: " + prefix + r"(\d+)", section)
            output = re.search(r"\[TTY\]  cmd: " + prefix + "(.*)", section)
            row = dict(stage=self.stage, command=cmd, exit=int(status[1]) if status else None,
                       tty_preview=output[1] if output else None)
            self.rows.append(row)
            (work / "commands.json").write_text(json.dumps(self.rows, indent=2) + "\n")
            if row["exit"] != exit_code or not output or (expected and not re.search(expected, output[1])):
                raise RuntimeError(str(row))
            return output[1]

        def git(args, expected=None):
            return record(f"/bin/git --no-pager -C {REPO} {args}", expected)

        def native_file(path, destination):
            record(f"cp {REPO}/{path} /state/users/0/{destination}")

        def clean():
            git("status --porcelain", r"^<empty>$")

        def snapshot(number, branch):
            clean()
            ids = {
                kind: git(f"rev-parse {revision}", r"^[0-9a-f]{40}\\n$")[:40]
                for kind, revision in (("commit", "HEAD"), ("tree", "HEAD:"), ("blob", "HEAD:sample"))
            }
            for kind, oid in ids.items():
                native_file(f".git/objects/{oid[:2]}/{oid[2:]}", f"{kind}{number}")
            record(f"cat {REPO}/.git/HEAD", re.escape(f"ref: refs/heads/{branch}" + r"\n"))
            native_file(f".git/refs/heads/{branch}", f"ref{number}")
            native_file(".git/HEAD", f"head{number}")
            native_file(".git/index", f"index{number}")
            native_file("sample", f"work{number}")
            for lock in ("index.lock", "HEAD.lock", "config.lock", f"refs/heads/{branch}.lock"):
                record(f"stat {REPO}/.git/{lock}", r"cannot stat", exit_code=1)
            self.history.append(dict(number=number, branch=branch, **ids))
            (work / "history.json").write_text(json.dumps(self.history, indent=2) + "\n")

        try:
            record("/mnt/hash /bin/git", re.escape(GIT_SHA + r"\n"))
            record("/bin/git --version", r"git version 2\.56\.1")
            record(f"/bin/git init -b main {REPO}")
            clean()
            for key, value in (("user.name", "Tester"), ("user.email", "tester@localhost"),
                               ("commit.gpgsign", "false"), ("core.editor", "false")):
                git(f"config --local {key} {value}")
            record(f"cp /mnt/sample {REPO}/sample")
            git("add sample")
            git("status --porcelain", re.escape(r"A  sample\n"))
            git("diff --cached", r"diff --git")

            self.stage = "initial_commit"
            git('commit --no-gpg-sign -m "Initial commit"')
            clean()
            git("rev-parse HEAD", r"^[0-9a-f]{40}\\n$")
            git("log --oneline", "Initial commit")
            git("show HEAD", "commit")
            git("cat-file -t HEAD", re.escape(r"commit\n"))
            git("cat-file -p HEAD", r"^tree [0-9a-f]{40}")
            git("ls-files", re.escape(r"sample\n"))
            native_file(".git/config", "gitcfg")
            snapshot(1, "main")

            self.stage = "second_commit"
            record(f"cp /mnt/sample2 {REPO}/sample")
            record(f"cat {REPO}/sample", re.escape(FIXTURES[1].decode().strip() + r"\n"))
            try:
                git("diff", r"diff --git")
            except RuntimeError as error:
                self.behavior_failures.append(str(error))
                (work / "behavior-failures.json").write_text(
                    json.dumps(self.behavior_failures, indent=2) + "\n")
                record(f"stat {REPO}/sample")
                git("status --porcelain")
                git("ls-files --debug")
            git("add sample")
            git("diff --cached", r"diff --git")
            git('commit --no-gpg-sign -m "Second commit"')
            snapshot(2, "main")

            self.stage = "branches"
            git("branch", "main")
            git("switch -c feature")
            record(f"cp /mnt/sample3 {REPO}/sample")
            record(f"cat {REPO}/sample", re.escape(FIXTURES[2].decode().strip() + r"\n"))
            git("add sample")
            git('commit --no-gpg-sign -m "Feature commit"')
            snapshot(3, "feature")
            for branch, number, expected in (("main", 4, 2), ("feature", 5, 3)):
                git(f"switch {branch}")
                snapshot(number, branch)
                if any(self.history[-1][kind] != self.history[expected - 1][kind]
                       for kind in ("commit", "tree", "blob")):
                    raise RuntimeError(f"Wrong object identities after switching to {branch}")
            git("log --all --oneline", r"Feature commit.*Second commit.*Initial commit")
            record(f"ls -a {REPO}/.git", r"^(?!.*\.lock)")
            record(f"ls -a {REPO}/.git/refs/heads", r"^(?!.*\.lock)(?=.*main)(?=.*feature)")
            self.stage = "full_fsck"
            try:
                git("fsck --full")
            except RuntimeError as error:
                self.integrity_problem = str(error)
                (work / "full-fsck-problem.json").write_text(self.integrity_problem + "\n")
                self.stage = "split_fsck"
                git("refs verify", r"^<empty>$")
                git("commit-graph verify", r"^<empty>$")
                git("multi-pack-index verify", r"^<empty>$")
                git("-c core.commitGraph=false -c core.multiPackIndex=false "
                    "fsck --full --no-references --no-progress", r"^<empty>$")
        except RuntimeError as error:
            self.problem = dict(stage=self.stage, error=str(error))
            (work / "problem.json").write_text(json.dumps(self.problem, indent=2) + "\n")
            self.stage = "failure_inspection"
            for args in (("cat", ".git/HEAD"), ("ls -a", ".git"), ("ls -a", ".git/refs/heads"),
                         ("ls -a", ".git/objects"), ("ls -a", ".")):
                try:
                    record(f"{args[0]} {REPO}/{args[1]}")
                except RuntimeError:
                    pass
        self.stage = "regression"
        record("/mnt/perm")
        record("/mnt/owner")
        record("stat /tmp/perm/data", "Mode: 0o644")


def verify_closed_image(work, history, *, check_vectors=True):
    def read(name):
        return subprocess.check_output(["mtype", "-i", str(work / "state.raw"), f"::users/0/{name}"])

    def require(condition, label):
        if not condition:
            raise RuntimeError(f"Independent verification failed: {label}")

    if check_vectors:
        require(read("VEC.BIN") == b"a" + bytes(i % 97 for i in range(4095, 8190)) + b"a",
                "closed FAT vectored payload")
    verified = []
    for entry in history:
        number = entry["number"]
        fixture = (1, 2, 3, 2, 3)[number - 1]
        objects = {}
        for kind in ("commit", "tree", "blob"):
            raw = zlib.decompress(read(f"{kind}{number}"))
            header, payload = raw.split(b"\0", 1)
            require(header == f"{kind} {len(payload)}".encode(), "object header")
            require(hashlib.sha1(raw).hexdigest() == entry[kind], "object identity")
            objects[kind] = payload
        require(objects["blob"] == read(f"work{number}") == FIXTURES[fixture - 1], "blob and worktree")
        blob_id = bytes.fromhex(entry["blob"])
        require(objects["tree"] == b"100644 sample\0" + blob_id, "tree")
        headers, message = objects["commit"].split(b"\n\n", 1)
        require(message == SUBJECTS[fixture - 1].encode() + b"\n", "commit message")
        require(headers.splitlines()[0] == f'tree {entry["tree"]}'.encode(), "commit tree")
        require([line for line in headers.splitlines() if line.startswith(b"parent ")] ==
                ([f'parent {history[fixture - 2]["commit"]}'.encode()] if fixture > 1 else []),
                "commit parent")
        for ident in (b"author", b"committer"):
            require(re.search(rb"(?m)^" + ident + rb" Tester <tester@localhost> \d+ [+-]\d{4}$",
                              headers), "commit identity")
        require(read(f"head{number}") == f'ref: refs/heads/{entry["branch"]}\n'.encode(), "HEAD")
        require(read(f"ref{number}") == entry["commit"].encode() + b"\n", "branch ref")
        index = read(f"index{number}")
        require(index[:12] == b"DIRC\0\0\0\x02\0\0\0\x01", "index header")
        require(index[36:40] == b"\0\0\x81\xa4" and index[52:72] == blob_id and
                index[72:81] == b"\0\x06sample\0", "index entry")
        require(hashlib.sha1(index[:-20]).digest() == index[-20:], "index checksum")
        verified.append(dict(**entry, commit_text=objects["commit"].decode(),
                             blob_text=objects["blob"].decode(), index_bytes=len(index)))
    if verified:
        config = read("gitcfg")
        require(all(value in config for value in
                    (b"name = Tester", b"email = tester@localhost", b"gpgsign = false", b"editor = false")),
                "repository-local config")
    (work / "independent.json").write_text(json.dumps(verified, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for argument in ("elf", "output", "hash_tool"):
        parser.add_argument(argument, type=Path)
    args = parser.parse_args()
    runner = History(None, None, False)
    runner.hash_tool = args.hash_tool
    runner.qemu_options = ["-accel", "kvm", "-cpu", "host"]
    run(args.elf, args.output.resolve(), 1, False, supported_state=True, measurements=runner)
    verify_closed_image(args.output, runner.history)
    if runner.problem:
        raise SystemExit(f"Local history qualification stopped: {runner.problem}")
    if runner.behavior_failures or runner.integrity_problem:
        raise SystemExit("Local history was created; some compatibility checks failed")
