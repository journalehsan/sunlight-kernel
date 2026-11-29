# SunlightOS

**Version:** 0.1.51 ([versioning policy](RELEASE_NAMING_CHARTER.md))

> SunlightOS is a future-first, open-source microkernel desktop: minimal like
> UNIX, modern in experience, and intelligent by design.

**SunlightOS** is an independent, experimental operating system written in
Rust. It is built around a microkernel-oriented architecture, small
UNIX-like tools, clean service boundaries, a compact modern desktop, and
local-first intelligence.

The kernel provides scheduling, IPC, memory management, and capability
brokering. Everything else — drivers, filesystems, networking, services, and
apps — lives in user space.

`sunlight-docserv` now prefers Hayro 0.8.0 for PDF rendering on the Linux GNU
host. **Hayro remains host-only:** the full renderer cannot yet build or render
natively on SunlightOS, and it is not routed through Helios. The existing PDF
Reader UI and shared Document Canvas are unchanged. MuPDF 0.4 and its Ghostscript
adapter are disabled by default and retained under `mupdf-legacy` for reference
and explicit rollback. Normal OS builds include the viewer UI while leaving the rendering service
disabled; the legacy guest renderer build additionally requires `DOCSERV_BACKEND=mupdf-legacy`.
See [document viewer build and verification](docs/document-viewer.md).

SunlightOS exists to prove that a modern system can be small, understandable,
fast, open, and intelligent without becoming heavy or chaotic. It is not only
a research artifact: it aims to be a real daily-driver desktop seed with
files, an editor, calendar, settings, notifications, tasks, and eventually
WiseOwl working together.

<p align="center">
  <img src="docs/images/SunlightOS-Logo.png" alt="SunlightOS logo" width="900">
</p>

<table>
  <tr>
    <td><img src="docs/images/Levobo-Thinkpad-Sunligt)S-VortexShell-1.jpeg" alt="SunlightOS on ThinkPad, overview 1" width="100%"></td>
    <td><img src="docs/images/Levobo-Thinkpad-Sunligt)S-VortexShell-2.jpeg" alt="SunlightOS on ThinkPad, overview 2" width="100%"></td>
    <td><img src="docs/images/Levobo-Thinkpad-Sunligt)S-VortexShell-3.jpeg" alt="SunlightOS on ThinkPad, terminal" width="100%"></td>
  </tr>
  <tr>
    <td><img src="docs/images/Levobo-Thinkpad-Sunligt)S-VortexShell-4.jpeg" alt="SunlightOS on ThinkPad, file manager" width="100%"></td>
    <td><img src="docs/images/Levobo-Thinkpad-Sunligt)S-VortexShell-1.jpeg" alt="SunlightOS on ThinkPad, overview 3" width="100%"></td>
  </tr>
</table>

## Philosophy

- **Microkernel by design.** Keep privileged mechanisms in the kernel and
  move service logic, drivers, and filesystems into user space where the
  available interfaces allow it.
- **Small focused tools.** Each component does one job well. The shell is a
  shell. A service manager manages services. Calendar is a calendar.
- **Shared local state.** sunlight-kv provides lightweight persistent storage
  for settings, events, tasks, and notifications so apps cooperate without
  fragile file formats or polling loops.
- **Local intelligence.** WiseOwl is planned as an assistant woven into the
  workflow — not a chatbot overlay — for reminders, automation, and awareness
  that respects the user and the system.
- **Future-first.** SunlightOS is not recreating the past. It aims to start
  the future early: minimal, modern, efficient, open-source, local-first, and
  intelligent by design.
- **Visible daily workflows.** Strong architecture ideas must translate into
  real user-facing tools and a coherent desktop experience.

## Architecture

- **Kernel (ring 0)** handles scheduling, memory, IPC, and capabilities. It also
  retains some hardware drivers and legacy VFS paths.
- **User space (ring 3)** hosts system services, the TCP/IP stack, and drivers
  including audio and USB mouse.
- **Helios** runs Linux applications in ring 3 with Linux syscall handling in
  the kernel. Service-backed operations use IPC where a route exists.

See the [ownership boundaries](docs/architecture/ownership-boundaries.md) for
the current split and the build profiles that affect VFS ownership.

## Kernel Minimalism and Ownership Boundaries

SunlightOS is a service-oriented microkernel operating system. Keeping the kernel small is an architectural requirement, not an optional optimization.

- Read [`docs/architecture/ownership-boundaries.md`](docs/architecture/ownership-boundaries.md) before implementing subsystem changes.
- Keep mechanisms in Ring 0 and policies in Ring 3 whenever possible.
- Never introduce a second authoritative owner of existing subsystem state.
- Never bypass an existing userspace service merely because a direct kernel implementation is easier or faster to develop.
- Bootstrap mechanisms must not silently become permanent runtime implementations.
- The existence of a userspace service does not prove that its responsibilities are actually handled in userspace.
- Prefer extending existing IPC contracts over introducing new kernel-resident implementations.
- Kernel growth must have an explicit architectural justification.
- Performance alone is not sufficient justification for moving a userspace subsystem into the kernel. Measure first, optimize IPC second.
- Document any ownership boundary changes and add regression tests to prevent architectural drift.

We plan to make the kernel more compact by moving service responsibilities into
Ring 3 and retiring legacy kernel paths once their replacements are verified.

When in doubt, preserve the microkernel architecture rather than choosing the shortest implementation path.

## Milestone

SunlightOS has reached the point where the kernel core is stable. The remaining work is primarily in Ring 3: drivers, services, userland tools, and polish.

Latest code metrics from Day 25:

- Rust code: 100,362 total lines / 90,640 non-blank
- Documentation: 38,845 total lines / 30,760 non-blank
- All tracked files: 152,228 total lines / 124,879 non-blank
- Rust files: 305
- Cargo manifests: 69
- All tracked files: 529

Microkernel split:

- Kernel Rust: 17,717 lines / 15,954 non-blank
- Non-kernel Rust: 82,645 lines / 74,686 non-blank
- Non-kernel to kernel ratio: 4.66:1 by lines, 4.68:1 by non-blank lines
- Cargo crate ratio: 68 non-kernel manifests to 1 kernel manifest

This is the point where SunlightOS is growing mostly through user-space services, apps, UI, shell, filesystem, networking, and libraries while the kernel stays compact.

## Prerequisites

- **Rust** (nightly toolchain — managed by `rust-toolchain.toml`)
- **QEMU** (`qemu-system-x86_64`)
- **xorriso** (for ISO creation)
- **git**, **make**, **gcc** (for building Limine bootloader)
- **musl-gcc**, **curl**, **unzip**, **binutils**, **ripgrep** (for embedded Yazi)
- **parted**, **dosfstools**, **kpartx** (optional, for `disk.sh`)

Install on Debian/Ubuntu:
```bash
sudo apt-get update
sudo apt-get install -y qemu-system-x86 xorriso git make gcc parted dosfstools musl-tools curl unzip binutils ripgrep
```

On Arch/Manjaro, `sudo pacman -S --needed musl` provides `musl-gcc`.
Install the Rust musl target with `rustup target add x86_64-unknown-linux-musl`.
The kernel build automatically builds missing Yazi artifacts from pinned upstream
sources; the first build requires network access. Later builds reuse the artifacts
under `target/`.

## Build Instructions

The first time, the toolchain will be automatically installed by rustup when you run cargo commands.

### Build and run (interactive):
```bash
./tools/build.sh
```
This compiles the kernel, creates a bootable ISO with the Limine bootloader, and launches QEMU with serial output.

### Check workspace compilation:

```bash
python3 tools/check_workspace.py
```

The workspace mixes freestanding, host, and native std targets. See
[workspace checks](docs/workspace-checks.md) for individual commands and test targets.

### Run automated test:
```bash
./tools/test.sh
```
This builds (if needed), runs QEMU with a timeout, and asserts that the expected boot messages are printed. Exits with code 0 on success, 1 on failure.

### Create test disk image:
```bash
./tools/disk.sh
```
Creates a 64MB FAT32 disk image at `target/sunlightos_disk.img`.

## Workspace Structure

```
sunlightos/
├── kernel/                  # sunlight-kernel — Ring 0 microkernel (no_std)
├── ipc/                     # sunlight-ipc — IPC message types and ABI
├── drivers/                 # sunlight-drivers — user-space driver framework
├── compat-linux/            # sunlight-compat-linux — Helios Linux compatibility
├── sunshell/                # Interactive shell and builtins
├── sunlight-tui/            # Graphical boot splash TUI
├── sunlight-tty/            # TTY client library
├── sunlight-fs/             # RamFS and VFS foundation
├── sunlight-fat/            # FAT32 parser
├── sunlight-virtio/         # Virtio PCI scan and block driver
├── sunlight-block/          # Block device layer
├── sunlight-net/            # TCP/IP stack, DNS resolver
├── sunlight-net-utils/      # ping and network applets
├── sunlight-fetch/          # HTTP download utility
├── sunlight-libc/           # Minimal libc for userland
├── sunlight-elf/            # ELF loader
├── sunlight-utils/          # User/group and system utilities
├── sunlight-tz/             # Timezone database and tzctl
├── sunlight-top/            # Process telemetry TUI
├── services/
│   ├── init/                # PID 1 nameserver bootstrap
│   ├── timer_server/        # Kernel timer IPC service
│   ├── timed/               # Localtime and clock daemon
│   ├── timezone_service/    # Timezone IPC service
│   ├── vfs_server/          # User-space VFS server
│   ├── tty_server/          # TTY multiplexer and login
│   ├── net_server/          # Network stack IPC bridge
│   ├── sunlightd/           # Service supervisor (systemd-like)
│   ├── sunlightctl/         # sunlightd control client
│   ├── sunlight-niced/      # Ring 3 nice daemon + nicectl CLI
│   └── sunlight-gcd/        # Ring 3 garbage collector for tasks/memory
├── docs/                    # Roadmaps, milestone notes, and design notes
└── tools/                   # Build scripts, test harness, disk tools
```

## Current Status

SunlightOS has completed its initial six foundation phases. Work is now organized by
subsystems and milestones rather than numbered phases.

**Foundation status:** Foundation Complete

**Current focus:** Post-Phase Stabilization. The project is shifting toward debugging,
reliability, SMP scheduler stabilization, desktop shell polish, core userland apps,
services, Ring 3 expansion, telemetry, capability/security hardening, and
power-aware scheduling.

## What's Working

### Kernel & Memory
- Physical and virtual memory managers with OOM handling
- Copy-on-write page faults for `fork()`
- `mmap` / `munmap` / `mprotect` syscall family
- **SunBurst scheduler** — adaptive round-robin with burst scoring and nice-aware quantum calculation
- IPC capability broker with shared-memory grants

### Ring 3 Services
- **sunlightd** — service supervisor with unit files, dependency graphs, and restart policy
- **sunlight-niced** — nice-value policy daemon (SunBurst Ring 3 integration); `nicectl` CLI needs polish
- **sunlight-gcd** — garbage collector for orphaned tasks and memory reclamation
- **timed** — localtime, clock, and NTP scaffold
- **timezone_service** — full IANA timezone table with `tzctl`

### Storage & Filesystem
- RamFS initramfs with `/etc/hosts`, `fstab`, and motd
- User-space VFS server with open/read/write/stat
- Virtio-blk driver and FAT32 `/boot` mount
- ELF loader, minimal libc, and exec-from-PATH
- Zram swap with LZ4 compression and reclaim loop

### Terminal & Shell
- Graphical boot TUI (`sunlight-tui`) with ISO 8×16 font
- TTY multiplexer with login screen, tabs, and scrollback
- User/group database, dynamic login prompt, and `passwd`
- **sunshell** — line editing, history, `cd`/`pwd`/`ls`, and builtins
- **sunlight-top** — live process telemetry TUI
- `sysfetch`, `free`, `uname`, and other applets via `/bin`

### Networking
- VirtioNet driver with DHCP and socket IPC
- DNS resolver with `/etc/hosts` lookup and upstream caching
- `ping` by hostname, `net_server` IPC bridge
- **sunlight-fetch** — chunked HTTP downloader integrated into RamFS
- TLS via rustls: working on Linux host builds; kernel integration pending

### Linux Compatibility (Helios)
- `fork`, signals, pipes, and Capsicum FD capabilities
- Helios syscall translation layer (ongoing)
- Block device and VFS syscall wiring

## Documentation

Detailed phase summaries, roadmaps, and design notes live in [`docs/`](docs/README.md).

## License

MIT / Apache-2.0 (to be determined)
