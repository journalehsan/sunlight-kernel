"""Qualify a private FAT mount and the unchanged Git in an ordinary session."""

import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import signal
import subprocess
import time

from test_helios_git_history import GIT_SHA
from test_vfs_integrated_guest import run

GUID = "6b2415af-29be-4cc1-82f1-1429296fb041"
START, BLOCKS = 2048, 128990
REPO = "/mnt/work/repo"


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


class PrivateWorkspace:
    typing_timing = (40, 0.08)
    auxiliary_marker = rf"\[FSTAB\] mounted PARTUUID={GUID} /mnt/work runtime=\d+"

    def __init__(self, work, hash_binary, prior=None, resume_staged=False):
        self.hash_binary = hash_binary
        self.prior = prior
        self.resume_staged = resume_staged
        self.error = None
        self.qemu_options = ["-accel", "tcg,thread=single", "-gdb",
                             f"unix:{work}/gdb.sock,server=on,wait=off"]

    def boot(self, work, read, guest, started):
        pass

    def prepare_images(self, work, images, setup):
        state, aux = images["state"], images["aux"]
        if self.prior:
            assert digest(aux) == digest(self.prior / "aux.raw")
            (work / "outside-before.sha256").write_text(
                (self.prior / "outside-partition.sha256").read_text())
            return
        volume = work / "initial.fat"
        setup("mkfs.fat", "-F", "32", "-s", "1", "-C", str(volume), str(BLOCKS // 2))
        (work / "readonly").write_bytes(b"read only\n")
        setup("mcopy", "-i", str(volume), str(work / "readonly"), "::readonly")
        setup("mattrib", "-i", str(volume), "+r", "::readonly")
        aux.unlink()
        with aux.open("xb") as disk:
            disk.truncate(131072 * 512)
        subprocess.run(["sfdisk", str(aux)], input=f"label: gpt\nstart={START}, size={BLOCKS}, type=U, uuid={GUID}\n",
                       text=True, capture_output=True, check=True)
        with aux.open("r+b") as disk, volume.open("rb") as fat:
            disk.seek(START * 512)
            shutil.copyfileobj(fat, disk)
        setup("sfdisk", "--verify", str(aux))
        with aux.open("rb") as disk:
            before = disk.read(START * 512)
            disk.seek((START + BLOCKS) * 512)
            before += disk.read()
        (work / "outside-before.sha256").write_text(hashlib.sha256(before).hexdigest() + "\n")
        setup("mcopy", "-i", str(state), str(self.hash_binary), "::hash")
        for name, flags in (("probe10n", ["-DNATIVE"]), ("probe10h", [])):
            binary = work / name
            setup("cc", "-Wall", "-Wextra", "-Werror", "-Os", "-static", "-nostdlib",
                  "-no-pie", "-fno-stack-protector", "-DPRIVATE_DATA", *flags,
                  "tools/tests/helios-persistent-storage.c", "-o", str(binary))
            if not flags:
                setup("bash", "tools/stamp_helios_elf.sh", str(binary))
            setup("mcopy", "-i", str(state), str(binary), f"::{name}")

    def closed_images(self, work, images):
        with images["aux"].open("rb") as disk:
            bounds = disk.read(START * 512)
            volume = disk.read(BLOCKS * 512)
            bounds += disk.read()
        filename = work / "outside-partition.sha256"
        checksum = hashlib.sha256(bounds).hexdigest() + "\n"
        assert checksum == (work / "outside-before.sha256").read_text()
        filename.write_text(checksum)
        partition = work / "workspace.fat"
        partition.write_bytes(volume)
        with (work / "gpt.fsck").open("wb") as log:
            subprocess.run(["sfdisk", "--verify", str(images["aux"])], stdout=log,
                           stderr=subprocess.STDOUT, check=True)
        return images | {"aux": partition}

    @contextmanager
    def chmod_trace(self, work):
        script = work / "chmod.gdb"
        script.write_text(f"""set pagination off
set confirm off
target remote {work}/gdb.sock
hbreak *0x7238bb
commands
silent
printf "CHMOD syscall=%ld mode=0%lo path=%s\\n", $rax, $rsi, (char *)$rdi
disable 1
enable 2
continue
end
hbreak *0x7238bd
commands
silent
printf "CHMOD result=%ld\\n", $rax
disable 2
enable 1
continue
end
disable 2
echo CHMOD trace ready\\n
continue
""")
        log = work / "chmod.log"
        with log.open("wb") as output, subprocess.Popen(
            ["gdb", "-nx", "-batch", "-x", str(script)], stdout=output,
            stderr=subprocess.STDOUT, start_new_session=True,
        ) as debugger:
            try:
                deadline = time.monotonic() + 15
                while "CHMOD trace ready" not in log.read_text():
                    if debugger.poll() is not None or time.monotonic() >= deadline:
                        raise RuntimeError("GDB breakpoint setup failed")
                    time.sleep(0.1)
                yield
            finally:
                if debugger.poll() is None:
                    debugger.send_signal(signal.SIGINT)
                    debugger.wait(timeout=10)

    def session(self, work, read, guest, started, login_started, command):
        rows = {}

        def record(cmd, expected=None):
            try:
                rows[cmd] = command(cmd, expected)
                return rows[cmd]
            except RuntimeError as error:
                rows[cmd] = str(error)
                raise
            finally:
                (work / "commands.json").write_text(json.dumps(rows, indent=2) + "\n")

        def git(args, expected=None):
            return record(f"/bin/git --no-pager -C {REPO} {args}", expected)

        try:
            record("/state/hash /bin/git", re.escape(GIT_SHA + r"\n"))
            record("/bin/git --version", r"^git version 2\.56\.1\\n$")
            if self.prior and not self.resume_staged:
                for name in ("n10", "h10"):
                    record(f"cat /mnt/work/{name}/final", r"^new\\n$")
                expected = json.loads((self.prior / "commit.json").read_text())
                assert git("rev-parse HEAD") == expected["head"]
                assert git("symbolic-ref HEAD") == expected["ref"]
                assert git("log -1 --format=%an") == expected["author"]
                assert git("ls-files --stage") == expected["index"]
                git("status --porcelain", r"^<empty>$")
                record(f"cat {REPO}/sample", r"^new\\n$")
                return
            if not self.resume_staged:
                for probe, directory in (("probe10n", "n10"), ("probe10h", "h10")):
                    record(f"/state/{probe}", r"storage PASS")
                    record(f"ls /mnt/work/{directory}", r"(?i)final")
            with self.chmod_trace(work):
                if not self.resume_staged:
                    record(f"/bin/git init -b main {REPO}")
                    git("config --local --get core.filemode", r"^false\\n$")
                    git("config --local user.name Tester")
                    git("config --local user.email tester@localhost")
                    record(f"cp /mnt/work/n10/final {REPO}/sample")
                    git("add sample")
                git("status --porcelain", r"^A  sample\\n$")
                git("diff --cached --no-color", r"\+new")
                git("commit -qm initial")
            values = {
                "head": git("rev-parse HEAD", r"^[0-9a-f]{40}\\n$"),
                "ref": git("symbolic-ref HEAD", r"^refs/heads/main\\n$"),
                "author": git("log -1 --format=%an", r"^Tester\\n$"),
                "index": git("ls-files --stage", r"^100644 "),
            }
            git("status --porcelain", r"^<empty>$")
            (work / "commit.json").write_text(json.dumps(values, indent=2) + "\n")
        except (AssertionError, RuntimeError) as error:
            self.error = error


class GrantControls(PrivateWorkspace):
    typing_timing = (70, 0.13)

    def session(self, work, read, guest, started, login_started, command):
        rows = []

        def attempt(cmd, expected_error=None):
            try:
                result = command(cmd)
                assert expected_error is None, (cmd, result)
            except RuntimeError as error:
                if expected_error is None:
                    raise
                result = str(error)
            rows.append({"command": cmd, "result": result})
            (work / "commands.json").write_text(json.dumps(rows, indent=2) + "\n")
            if expected_error:
                assert re.search(expected_error, result), result
            return result

        try:
            pattern = r"mount=(\d+) device=(\d+) protected=0 /mnt/work"
            old, source = re.search(pattern, attempt("storagectl mounts")).groups()
            attempt(f"storagectl mount {source} /mnt", r"exit [1-9]\d*: .*storagectl: error -1\b")
            attempt(f"storagectl unmount {old}")
            attempt(f"storagectl mount {source} /mnt/work")
            current, same_source = re.search(pattern, attempt("storagectl mounts")).groups()
            assert (current != old and source == same_source)
            attempt(f"storagectl unmount {old}", r"exit [1-9]\d*: .*storagectl: error -2\b")
            assert attempt(f"cat {REPO}/sample") == r"new\n"
        except (AssertionError, RuntimeError, AttributeError) as error:
            self.error = error


def verify_closed(work):
    image = work / "workspace.fat"
    timestamps = {}
    for directory in ("n10", "h10"):
        copy = work / f"{directory}-final"
        subprocess.run(["mcopy", "-m", "-i", str(image), f"::/{directory}/final", str(copy)],
                       env=os.environ | {"TZ": "UTC"}, check=True)
        assert copy.read_bytes() == b"new\n"
        timestamps[directory] = copy.stat().st_mtime_ns
        assert timestamps[directory] > 0 and timestamps[directory] % 2_000_000_000 == 0
    (work / "closed-timestamps.json").write_text(json.dumps(timestamps, indent=2) + "\n")
    if (work / "commit.json").exists() or work.name == "boot2":
        subprocess.run(["mcopy", "-s", "-i", str(image), "::/repo", str(work)], check=True)
        repo = work / "repo"
        assert (repo / "sample").read_bytes() == b"new\n"
        assert (repo / ".git/HEAD").read_text() == "ref: refs/heads/main\n"
        assert (repo / ".git/index").read_bytes().startswith(b"DIRC")
        assert not list((repo / ".git").rglob("*.lock"))
        with (work / "git-fsck.log").open("wb") as log:
            subprocess.run(["git", "-C", str(repo), "fsck", "--full", "--strict"],
                           stdout=log, stderr=subprocess.STDOUT, check=True)
    return timestamps


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("hash_binary", type=Path)
    parser.add_argument("--resume-staged", type=Path, help="copy a settled, staged first boot")
    parser.add_argument("--controls-from", type=Path, help="test management on a copy of a closed image")
    args = parser.parse_args()
    assert digest(Path("target/git-helios/git")) == GIT_SHA
    if args.controls_from:
        work = args.work.absolute()
        workload = GrantControls(work, args.hash_binary, args.controls_from)
        run(args.elf, work, 1, False, login_shutdown_only=True, supported_state=True,
            prior_images=args.controls_from, replay_state=True, measurements=workload)
        if workload.error:
            raise workload.error
        return
    args.work.mkdir()
    initial = args.work.absolute() / "boot1"
    for stage in (1, 2):
        prior = initial if stage == 2 else args.resume_staged
        work = args.work.absolute() / f"boot{stage}"
        workload = PrivateWorkspace(work, args.hash_binary, prior, stage == 1 and prior is not None)
        run(args.elf, work, 1, False, login_shutdown_only=True, supported_state=True,
            prior_images=prior, replay_state=True, measurements=workload)
        if workload.error:
            if stage == 1 and (work / "chmod.log").exists():
                verify_closed(work)
            raise workload.error
        timestamps = verify_closed(work)
        if prior:
            assert timestamps == json.loads((prior / "closed-timestamps.json").read_text())


if __name__ == "__main__":
    main()
