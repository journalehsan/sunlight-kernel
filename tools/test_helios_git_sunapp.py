#!/usr/bin/env python3
"""Replay a copy of the closed GIT-10 workspace with the image-bundled Git."""

import argparse
from pathlib import Path
import re

from test_helios_git_authorized_storage import PrivateWorkspace, digest
from test_helios_git_history import GIT_SHA
from test_vfs_integrated_guest import run


class BundleSession(PrivateWorkspace):
    def session(self, work, read, guest, started, login_started, command):
        bundle = "/Applications/Git.sunapp/Program/git"
        command(f"stat {bundle}", r"4429976")
        command("git --version", r"^git version 2\.56\.1")
        command("git help -a", "Main Porcelain Commands")
        repo = "git -C /mnt/work/repo"
        command(f"{repo} status", "working tree clean")
        command(f"{repo} rev-parse HEAD", "cbb1a19870d8751b66afb7bc76668b9057610a85")
        command(f"{repo} ls-files --stage", "100644")
        command(f"{repo} branch sunapp-check")
        command(f"{repo} branch -d sunapp-check", "Deleted branch sunapp-check")
        command("btop", quit_key="q")
        command(f"{repo} status", "working tree clean")
        serial = read()
        assert re.search(r"\[EXEC\] git fg pid=\d+", serial)
        assert bundle in serial


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf", type=Path)
    parser.add_argument("work", type=Path)
    parser.add_argument("prior", type=Path)
    args = parser.parse_args()
    assert digest(Path("Git.sunapp/Program/git")) == GIT_SHA
    session = BundleSession(args.work, None, args.prior)
    session.qemu_options = ["-accel", "tcg,thread=single"]
    run(args.elf, args.work, 1, False, login_shutdown_only=True,
        measurements=session, prior_images=args.prior, replay_state=True)


if __name__ == "__main__":
    main()
