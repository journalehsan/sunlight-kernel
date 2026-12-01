# HELIOS-GIT-12: Git.sunapp packaging

See the [bundle README](../../Git.sunapp/README.md) for the format-1 manifest,
payload checksum, build provenance, licensing, launch behavior and runtime
limitations. SunShell and the desktop resolve the same manifest entry.
The final release kernel embeds a VFS image containing one exact copy of the
qualified ELF, at the bundle entry. The only `/bin/git` text in that VFS
image is in the README.

Authenticated QEMU checks used a disposable copy of the closed GIT-10
workspace at one vCPU. SunShell ran `git --version`, `git help -a`, and
`git -C /mnt/work/repo status`, verified the existing HEAD and index, and
created and deleted a test branch. Btop launched and exited on `q`. The
serial log records Git process reaping and zero open descriptions and
references at orderly shutdown. Both closed FAT checks and both unchanged
ownership guards passed.

Start and Search each opened Sunlight Terminal and displayed Git's version.
The final Start run also displayed output from a subsequent `echo violet`
at the ordinary prompt, then reaped the PTY shell after `exit`. Search
passed in a fresh session before adding the image's pager default. A
follow-up Search launch immediately after exiting the Start terminal did
not reach a second Git process in the final desktop run. Sequential
relaunch and Terminal window teardown remain unqualified, as do additional
storage authorization and SMP matrices.

Evidence is under `target/helios-git-12/`: `tty-repo.log`,
`tty-repo/serial.log`, `desktop-retry/git-terminal.png`, and
`desktop-complete/` (serial and scanout captures).
