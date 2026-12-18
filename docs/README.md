# Sunlight OS Documentation

This directory groups project documentation by subsystem and purpose. Historical
phase plans and session reports are kept under `history/`; current work should
be documented alongside its subsystem.

## Start here

- [Build and boot Sunlight OS](../README.md#build-instructions)
- [Check the Rust workspace](workspace-checks.md)
- [Trace kernel and user-space ownership](architecture/ownership-boundaries.md)
- [Desktop compositor](architecture/sunlight-gpu-comp-05f.md),
  [media playback](architecture/sunlight-media-04b.md), and
  [high-resolution timers](architecture/sunlight-time-hr-05f.md)

## Project metrics

Run [count-lines.py](../count-lines.py) from the repository root. By default
it reads working copies of Git-tracked files and skips vendored code, evidence,
and recognized generated files. Use `--mode filesystem` to include untracked
files. Physical lines include comments and blank lines.

- `--subsystems` ranks source trees by their share of all counted source lines.
  Each file contributes to one row. Programs in `services/` include desktop
  components and utilities as well as daemons.
- `--details` adds language totals, the 15 largest first-party Rust components,
  and large Rust files and directories. Components are top-level directories
  with each `services/<name>/` counted separately. They differ from Cargo
  workspace members. Rust outside the kernel includes host tools and tests.
- `--json` includes the full `rust_components` breakdown. Test indicators
  identify files containing test code and do not measure pass rates or coverage.

```bash
python3 count-lines.py --markdown /tmp/sunlight.md
python3 count-lines.py --json > /tmp/sunlight.json
python3 count-lines.py --save-snapshot /tmp/before.json
# After changing the checkout, use the same scan options and script version.
python3 count-lines.py --save-snapshot /tmp/after.json
python3 count-lines.py --compare /tmp/before.json /tmp/after.json
```

## Subsystems

- `Arch/` — architecture notes.
- `audio/` — audio capture, playback, and regression notes.
- `GUI/` — display protocol, graphical interface, and desktop notes.
- `ipc/` — IPC, capability, and performance documentation.
  [Native and Helios performance roadmap](ipc/syscall-and-ipc-performance-roadmap.md)
- `kernel/` — kernel internals, scheduling, memory, and hardware notes.
- `libc/` — libc and userspace compatibility work.
- `networking/` — network services, DNS, TLS, and HTTP notes.
- `security/` — authentication, authorization, secrets, and security audits.
- `services/` — service design and implementation notes.
- `storage/` — filesystems, block devices, mounting, and swap.
- `terminal/` — terminal behavior, lifecycle, and responsiveness.
- `wiseowl/` — Wise Owl contracts, design, and implementation notes.
- `apps/` — application documentation.
- `rappid-rabbit/` — browser project notes.

Other existing folders cover SSH, Helios Linux compatibility, VMware, Solaris,
session management, shell, Unix conformance, icons, fonts, images, and fixtures.

## Guides and history

- `guides/` — user and developer guides, including TUI usage and tooling.
- `history/phases/` — numbered phase plans, summaries, and milestone records.
- `history/session-notes/` — session summaries and dated working notes.

The early foundation phases are complete. New work is tracked by subsystem and
milestone rather than by numbered phase.

## Framebuffer Login Background

The framebuffer login screen supports an optional static background image:

- Asset path in VFS: `/usr/share/sunlightos/backgrounds/login-background.tga`
- The image is embedded directly in the `tty_server` binary at compile time.
- Format: TGA type 2 (uncompressed true-color), 24 bpp.
- It is rendered with aspect-fill behavior and an approximately 40% dark overlay
  for readability.
- A missing or malformed image fails the build; at runtime the decoder validates
  the header and falls back to a plain dark background on parse failure.
