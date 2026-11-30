"""Drive unchanged Git with Native spawn inside the authenticated guest."""

import argparse
import hashlib
import json
from pathlib import Path
import shlex
import socket
import subprocess
import time
import zlib

import test_helios_git_history as history
from test_vfs_integrated_guest import run

REPO = history.REPO
STATE = "/state/users/0"
SAME = b"SunlightOS Git same bytes edited!\n"


class Consistency(history.History):
    def prepare(self, work):
        self.work = work
        self.rows = []
        self.qemu_options = ["-accel", "kvm", "-cpu", "host",
                             "-qmp", f"unix:{work / 'observe.sock'},server=on,wait=off"]

    def seed(self, work, image, setup):
        super().seed(work, image, setup)

        def install(path, name):
            setup("mcopy", "-i", str(image), str(path), f"::{name}")

        for name, flags in (("natstat", ["-DNATIVE"]), ("linstat", []),
                            ("rapid", ["-DNATIVE", "-DRAPID"])):
            binary = work / name
            setup("cc", "-Wall", "-Wextra", "-Werror", "-Os", "-static", "-nostdlib",
                  "-no-pie", "-fno-stack-protector", "-mno-sse", *flags,
                  "tools/tests/helios-git-timestamps.c", "-o", str(binary))
            if not flags:
                setup("bash", "tools/stamp_helios_elf.sh", str(binary))
            install(binary, name)

        def command(argv, expected=None, exit_code=0, output=None):
            output = output or f"o{len(self.rows)}"
            self.rows.append(dict(argv=argv, expected=expected, exit_code=exit_code, output=output))

        def copy(source, destination, object_id_file=None):
            self.rows.append(dict(source=source, destination=destination, object_id_file=object_id_file))

        def git(args, expected=None, exit_code=0, output=None):
            command(["/bin/git", "--no-pager", "-c", "color.ui=false", "-C", REPO,
                     *shlex.split(args)], expected, exit_code, output)

        command(["/mnt/hash", "/bin/git"], history.GIT_SHA + "\n")
        command(["/bin/git", "--version"], "git version 2.56.1\n")
        command(["/bin/git", "init", "-b", "main", REPO])
        if self.short or self.timestamps_only:
            (work / "gitcfg").write_text(
                "[core]\n\trepositoryformatversion = 0\n\tfilemode = true\n"
                "\tbare = false\n\tlogallrefupdates = true\n[user]\n"
                "\tname = Tester\n\temail = tester@localhost\n[commit]\n\tgpgsign = false\n")
            install(work / "gitcfg", "gitcfg")
            copy("/mnt/gitcfg", f"{REPO}/.git/config")
        if self.timestamps_only:
            same = SAME.rstrip(b"\n").ljust(len(history.FIXTURES[0]) - 1, b"!") + b"\n"
            assert len(same) == len(history.FIXTURES[0])
            (work / "same").write_bytes(same)
            install(work / "same", "same")
            copy("/mnt/sample", f"{REPO}/sample")
            git("add sample")
            git('commit --no-gpg-sign -m "Initial commit"')
            git("status --porcelain", "")
            command(["/mnt/natstat"], output="native1")
            command(["/mnt/linstat"], output="linux1")
            copy("/mnt/same", f"{REPO}/sample")
            command(["/mnt/rapid"], "same tick and later tick observed\n")
            command(["/mnt/natstat"], output="native2")
            command(["/mnt/linstat"], output="linux2")
            git("status --porcelain", " M sample\n")
            git("diff", output="diff2")
            git("add sample")
            git("diff --cached", output="stage2")
            git('commit --no-gpg-sign -m "Second commit"')
            git("status --porcelain", "")
            git("cat-file blob HEAD:sample", same.decode())
            self.compile_sequence(work, setup, install, copy)
            return
        if self.short:
            for number, subject in enumerate(history.SUBJECTS, 1):
                if number == 3:
                    git("switch -c feature")
                sample = f"sample{number}" if number > 1 else "sample"
                copy(f"/mnt/{sample}", f"{REPO}/sample")
                git("add sample")
                git(f"commit --no-gpg-sign -m {shlex.quote(subject)}")
            for branch in ("main", "feature", "main", "feature"):
                git(f"switch {branch}")
                git("status --porcelain", "")
            self.compile_sequence(work, setup, install, copy)
            return
        git("status --porcelain", "")
        for key, value in (("user.name", "Tester"), ("user.email", "tester@localhost"),
                           ("commit.gpgsign", "false"), ("core.editor", "false")):
            git(f"config --local {key} {value}")
        copy("/mnt/sample", f"{REPO}/sample")
        git("add sample")
        git('commit --no-gpg-sign -m "Initial commit"')
        git("status --porcelain", "")

        def snapshot(number, branch):
            for kind, rev in (("commit", "HEAD"), ("tree", "HEAD:"), ("blob", "HEAD:sample")):
                git(f"rev-parse {rev}", output=f"{kind}{number}")
                if number <= 3:
                    copy(f"{REPO}/.git/objects/", f"{STATE}/raw{kind}{number}",
                         f"/tmp/{kind}{number}")
            for path, name in ((".git/HEAD", "head"), (f".git/refs/heads/{branch}", "ref"),
                               (".git/index", "index"), ("sample", "work")):
                copy(f"{REPO}/{path}", f"{STATE}/{name}{number}")

        snapshot(1, "main")
        if not self.baseline:
            command(["/mnt/natstat"], output="native1")
            command(["/mnt/linstat"], output="linux1")
        same = SAME.rstrip(b"\n").ljust(len(history.FIXTURES[0]) - 1, b"!") + b"\n"
        assert len(same) == len(history.FIXTURES[0])
        if not self.baseline:
            (work / "same").write_bytes(same)
            install(work / "same", "same")
        copy("/mnt/sample2" if self.baseline else "/mnt/same", f"{REPO}/sample")
        if not self.baseline:
            command(["/mnt/rapid"], "same tick and later tick observed\n")
            command(["/mnt/natstat"], output="native2")
            command(["/mnt/linstat"], output="linux2")
        git("status --porcelain", " M sample\n")
        git("diff", output="diff2")
        git("add sample")
        git("diff --cached", output="stage2")
        git('commit --no-gpg-sign -m "Second commit"')
        git("status --porcelain", "")
        snapshot(2, "main")
        git("switch -c feature")
        copy("/mnt/sample3", f"{REPO}/sample")
        git("status --porcelain", " M sample\n")
        git("diff", output="diff3")
        git("add sample")
        git("diff --cached", output="stage3")
        git('commit --no-gpg-sign -m "Feature commit"')
        git("status --porcelain", "")
        snapshot(3, "feature")
        for number, branch in ((4, "main"), (5, "feature"), (6, "main"), (7, "feature")):
            git(f"switch {branch}")
            git("status --porcelain", "", output=f"switch{number}")
            snapshot(number, branch)
        git("fsck --full --no-progress", exit_code=25, output="fsckfull")
        git("refs verify", "")
        git("commit-graph verify", "")
        git("multi-pack-index verify", "")
        git("-c core.commitGraph=false -c core.multiPackIndex=false "
            "fsck --full --no-references --no-progress", "")
        copy(f"{REPO}/.git/config", f"{STATE}/gitcfg")
        for lock in ("HEAD.lock", "index.lock", "config.lock",
                     "refs/heads/main.lock", "refs/heads/feature.lock"):
            command(["/bin/stat", f"{REPO}/.git/{lock}"], exit_code=1)

        self.compile_sequence(work, setup, install, copy)

    def compile_sequence(self, work, setup, install, copy):
        for row in self.rows[:]:
            if "argv" in row and (row["expected"] is not None or not row["output"].startswith("o")):
                name = row["output"]
                copy(f"/tmp/{name}", f"{STATE}/{name}")

        lines = ["static const struct command commands[] = {"]
        for row in self.rows:
            if "argv" in row:
                argv = ", ".join(map(json.dumps, row["argv"]))
                path = json.dumps(f"/tmp/{row['output']}")
                lines.append(f'    {{.output={path}, .exit_code={row["exit_code"]}, .argv={{{argv}}}}},')
            else:
                source, destination = map(json.dumps, (row["source"], row["destination"]))
                id_file = json.dumps(row["object_id_file"]) if row["object_id_file"] else "0"
                lines.append(f"    {{.source={source}, .destination={destination}, .object_id_file={id_file}}},")
        (work / "sequence.h").write_text("\n".join(lines + ["};", ""]))
        (work / "sequence.json").write_text(json.dumps(self.rows, indent=2) + "\n")
        setup("cc", "-Wall", "-Wextra", "-Werror", "-Os", "-static", "-nostdlib", "-no-pie",
              "-fno-stack-protector", "-I", str(work),
              "tools/tests/helios-git-sequence.c", "-o", str(work / "sequence"))
        install(work / "sequence", "sequence")

    def capture(self):
        with socket.socket(socket.AF_UNIX) as connection, (
                self.work / "stall-qmp.jsonl").open("w") as log:
            connection.settimeout(4)
            connection.connect(str(self.work / "observe.sock"))
            stream = connection.makefile("rwb")
            log.write(stream.readline().decode())

            def request(name, arguments=None):
                query = dict(execute=name)
                if arguments:
                    query["arguments"] = arguments
                stream.write(json.dumps(query).encode() + b"\n")
                stream.flush()
                while True:
                    line = stream.readline()
                    if not line:
                        raise RuntimeError("QMP disconnected during evidence capture")
                    log.write(line.decode())
                    reply = json.loads(line)
                    if "return" in reply or "error" in reply:
                        return

            request("qmp_capabilities")
            for _ in range(5):
                request("query-status")
                request("human-monitor-command", {"command-line": "info registers"})
                time.sleep(0.25)

    def session(self, work, read, guest, started, login_started, command):
        self.observe(work, read, guest, started, ("authenticated_shell",), 40)
        try:
            command("/mnt/sequence", "Git sequence complete", timeout=900)
        except RuntimeError:
            self.capture()
            raise
        command("/mnt/perm")
        command("/mnt/owner")

    def verify(self):
        def read(name):
            return subprocess.check_output(
                ["mtype", "-i", str(self.work / "state.raw"), f"::users/0/{name}"])

        for row in self.rows:
            if row.get("expected") is not None:
                assert read(row["output"]).decode() == row["expected"], row
        if self.short:
            return
        if not self.baseline:
            before = read("native1")
            after = read("native2")
            assert before == read("linux1")
            assert after == read("linux2")
            assert all(int(old, 16) < int(new, 16) for old, new in zip(before.split(), after.split()))
        if self.timestamps_only:
            expected = b"@@ -1 +1 @@\n-" + history.FIXTURES[0] + b"+" + (self.work / "same").read_bytes()
            assert all(read(name).endswith(expected) for name in ("diff2", "stage2"))
            return
        for iteration, expected in ((4, 2), (5, 3), (6, 2), (7, 3)):
            for kind in ("commit", "tree", "blob", "work", "head", "ref"):
                assert read(f"{kind}{iteration}") == read(f"{kind}{expected}"), (iteration, kind)
        for number in range(1, 8):
            index = read(f"index{number}")
            blob = bytes.fromhex(read(f"blob{number}").decode().strip())
            branch = b"main" if number in (1, 2, 4, 6) else b"feature"
            assert index[:12] == b"DIRC\0\0\0\x02\0\0\0\x01"
            assert index[36:40] == b"\0\0\x81\xa4"
            assert index[52:81] == blob + b"\0\x06sample\0"
            assert hashlib.sha1(index[:-20]).digest() == index[-20:]
            assert read(f"head{number}") == b"ref: refs/heads/" + branch + b"\n"
            assert read(f"ref{number}") == read(f"commit{number}")
        repo = self.work / "verified-repo"
        gitdir = repo / ".git"
        gitdir.mkdir(parents=True)
        (gitdir / "refs/heads").mkdir(parents=True)
        (gitdir / "refs/tags").mkdir()
        for number in range(1, 4):
            for kind in ("commit", "tree", "blob"):
                oid = read(f"{kind}{number}").decode().strip()
                assert len(oid) == 40 and bytes.fromhex(oid)
                path = gitdir / "objects" / oid[:2] / oid[2:]
                path.parent.mkdir(parents=True, exist_ok=True)
                raw = read(f"raw{kind}{number}")
                decoded = zlib.decompress(raw)
                header, payload = decoded.split(b"\0", 1)
                assert header == f"{kind} {len(payload)}".encode()
                assert hashlib.sha1(decoded).hexdigest() == oid
                path.write_bytes(raw)
        for path, source in (("HEAD", "head7"), ("index", "index7"), ("config", "gitcfg"),
                             ("refs/heads/main", "ref2"), ("refs/heads/feature", "ref3")):
            (gitdir / path).write_bytes(read(source))
        (repo / "sample").write_bytes(read("work7"))

        def host_git(*args):
            return subprocess.check_output(["git", "-C", str(repo), *args])

        assert host_git("fsck", "--full", "--strict") == b""
        assert host_git("status", "--porcelain") == b""
        ids = [read(f"commit{number}").strip() for number in range(1, 4)]
        assert host_git("rev-list", "HEAD").splitlines() == ids[::-1]
        assert host_git("rev-parse", "refs/heads/main").strip() == ids[1]
        assert host_git("rev-parse", "refs/heads/feature").strip() == ids[2]
        for number, oid in enumerate(ids, 1):
            assert host_git("cat-file", "blob", oid.decode() + ":sample") == read(f"work{number}")
            assert host_git("cat-file", "tree", oid.decode() + ":") == (
                b"100644 sample\0" + bytes.fromhex(read(f"blob{number}").decode().strip()))
            assert host_git("show", "-s", "--format=%s", oid.decode()).strip() == history.SUBJECTS[number - 1].encode()
            fixture = (self.work / "same").read_bytes() if number == 2 and not self.baseline else history.FIXTURES[number - 1]
            assert read(f"work{number}") == fixture
        for number in (2, 3):
            before = read(f"work{number - 1}")
            after = read(f"work{number}")
            expected = b"@@ -1 +1 @@\n-" + before + b"+" + after
            for name in ("diff", "stage"):
                assert read(f"{name}{number}").endswith(expected)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("elf", "output", "hash_tool"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--baseline", action="store_true")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--short", action="store_true")
    mode.add_argument("--timestamps-only", action="store_true")
    parser.add_argument("--cpus", type=int, choices=(1, 2, 4), default=1)
    args = parser.parse_args()
    runner = Consistency(None, None, False)
    runner.hash_tool = args.hash_tool
    runner.baseline = args.baseline
    runner.short = args.short
    runner.timestamps_only = args.timestamps_only
    runner.prepare(args.output.resolve())
    run(args.elf, runner.work, args.cpus, False, supported_state=True, measurements=runner)
    runner.verify()
