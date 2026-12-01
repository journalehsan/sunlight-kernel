# Git for SunlightOS

SunlightOS publishes this format-1 bundle at `/Applications/Git.sunapp`.
`Manifest.toml` declares the Helios runtime, terminal application kind,
`Program/git` entry, and `Resources/icon.svg`. `Licenses/` carries Git,
zlib, and musl notices. The branching icon was drawn for this bundle.

SunShell resolves `git` through the shared application registry and runs the
manifest entry as a foreground child with the ordinary shell arguments,
environment, working directory, streams, and exit status. Choose **Git** in
Start or Search to open Sunlight Terminal. The PTY shell starts the same
bundle with `--version` and then shows its ordinary interactive prompt.
The bundle needs no extra privileges, storage grants, or `/bin/git`.
Like Btop, it is shipped in the boot image; there is no independent
install/uninstall transaction for image applications.

`Program/git` is the unchanged Git 2.56.1 Linux x86-64 static ELF from
HELIOS-GIT-11. SHA-256:
`1df52e733ac5a90d5040f053644c94a5b0d45991455c7368460aabf4a6e9bf6d`.
Git is by the Git contributors. The original
[`tools/build_helios_git.sh`](../tools/build_helios_git.sh) pins and verifies
the upstream Git and zlib 1.4 source archives, builds with musl and static
linking, strips the ELF, and stamps it for Helios. The image build uses the
qualified artifact directly.

This bundle supplies no external helpers, pager, manual pages, or templates.
The image's `/etc/gitconfig` sets `core.pager = cat`, which Git treats as
direct output. User configuration and `GIT_PAGER` can override this default.
Fork, syncfs, and network Git are outside this bundle's supported scope.
The [GIT-11 qualification](../docs/apps/helios-git-persistent-qualification.md)
records the limits of prior local repository and FAT persistence evidence.
