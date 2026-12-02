# HELIOS-QT-01 Qalculate and Qt theme qualification

**Qalculate execution is BLOCKED at artifact recovery.** The checkout has the
tracked SunApp manifest and the historical qualification reports. The previous
staging directory, untouched Qt executable, complete dependency snapshot,
candidate license directory and raw qualification evidence were unavailable
in the workspace and local artifact
search. The existing staging tool fails before it can read the original
snapshot. The app was not upgraded or rebuilt.

## Recovered metadata

| Artifact | Provenance and version | Bytes | SHA-256 |
| --- | --- | ---: | --- |
| SunApp manifest | Tracked `Qalculate.sunapp/Manifest.toml`, bundle format 1 | 177 | `d085083a83f54b14f0fa011d83eaabcec4795aaf1dcf287bffe3e597cb76ce55` |
| Qt base archive | Local pacman cache, Arch Linux `qt6-base 6.12.0-5` | 16,708,581 | `2b0415667846cb8aacd821bd43c1862f38b7409cbe3b7f85c25913bcf26bca62` |
| Qt Core | `usr/lib/libQt6Core.so.6.12.0` from that archive | 7,078,320 | `5205d073601b17d36c2e988378157747870122fef75b81d3ef5e38e05ca26f77` |
| Qt DBus | `usr/lib/libQt6DBus.so.6.12.0` from that archive | 840,704 | `90d25952f1e93522e0c37997c5fd52cfcb7baf5e233f86feedea2672b8dec4d2` |
| Qt Gui | `usr/lib/libQt6Gui.so.6.12.0` from that archive | 9,914,880 | `f259d516cf7624ef5ba9155eb10bf043f361cfb7ec58a3a54f958793aa1c1d10` |
| Qt Network | `usr/lib/libQt6Network.so.6.12.0` from that archive | 2,067,552 | `f0d3bbfea06883b3de52122b980a9273ffbce8506b92838966c3abed0e0683e3` |
| Qt WaylandClient | `usr/lib/libQt6WaylandClient.so.6.12.0` from that archive | 1,169,128 | `83670f0e9a55ce5bbb8ac2d563556f2cecb87ae4826b14b160016f07e60d25ae` |
| Wayland QPA plugin | `platforms/libqwayland.so` from that archive | 18,760 | `478fec00ca6d2eb4959ad4e9dbc6754e255c5eea98c96511981edf3e6fbae366` |
| XDG shell plugin | `wayland-shell-integration/libxdg-shell.so` from that archive | 113,832 | `30f80408883dc298a32668986a070af56d794e91e18c20c27dfc3d0721523ce1` |
| Qt Widgets | `usr/lib/libQt6Widgets.so.6.12.0` from that archive | 8,012,032 | `6119b5f81151bb9527bfe4607e1f1eb84a095a250b259e0e223f707ba0daa315` |
| glibc archive | Local pacman cache, Arch Linux `2.44+r78+gfcfb867c58ab-1` | 10,882,312 | `b6db2293b5c5dde6e0fe2c7e1f916b01a2dd3775f089640d8f8aa7c891057ae0` |
| GNU interpreter | `usr/lib/ld-linux-x86-64.so.2` from that archive | 263,152 | `0460a979877b7d7c1524d800b38205b70a7b27b294f933f05cbc92a77890b3ff` |
| libc | `usr/lib/libc.so.6` from that archive | 2,215,072 | `5884f2c5fdfcfca450fe536c1fba8c36d89d84fb0f851522078343b402bbccd9` |
| libqalculate | Installed Arch Linux `5.13.2-1`, `/usr/lib/libqalculate.so.23.3.15` | 7,745,304 | `7b1ecca5321337707c1341bbb77b88db179a0c12723845fcd52214d4d1bedca9` |

`target/helios-qt-01/cached-runtime-inventory.json` records per-file sizes
and SHA-256 for the recovered Qt DSOs, Wayland plugins, GNU interpreter,
libc and the regular files under the archive license directories. It includes package
metadata and library aliases. The archive members have no available prior
candidate hashes for comparison. The installed libqalculate package metadata
declares GPL-2.0-only and does not list a separate license file.

The historical [Qalculate audit](helios-qalculate.md) identifies the app
as Qalculate Qt 5.13.0 from upstream commit
`04a765857db5ac9a3589340a53e25c92d693ab0a`. Its candidate used Qt 6.12.0,
`platforms/libqwayland.so` and
`wayland-shell-integration/libxdg-shell.so`, and libqalculate 5.13.2-1.
The reports record 122,816,354 regular-file payload bytes and 78 resolved
dependency objects. The executable digest and final distribution license
review remain unavailable.

## Runtime boundaries

The historical exit 127 came from a diagnostic image that staged
`libQt6Widgets.so.6` and omitted `libQt6Gui.so.6`. GNU ld mapped Widgets
through its fixed remaps and BSS extension before advancing to Gui.
The previous static closure included Gui. Its guest resolution is still
unverified.

Current source inspection shows two earlier gates for an unchanged
historical input. The [Helios SunApp launch
validator](../../sunlight-libc/src/sun_exec.rs) requires the `HLNX01`
ELF marker outside its named debug fixture exceptions. The historical
closure preserved the unstamped executable. The
[GNU interpreter handoff](../../kernel/src/process/elf_loader.rs) is
under `debug_assertions` and a diagnostic feature. An ordinary release
image uses [static image loading](../../kernel/src/process/spawn.rs).
The raw historical executable is a GNU `ET_DYN` PIE with `PT_INTERP`.
A compatible trusted launch path needs both ELF personality selection and
interpreter handoff. These are source findings. There is no fresh Qalculate
child exit or guest linker error.

The [Wayland gateway](../../services/helios-wayland-fixture/src/main.rs)
is a native test service at `/sunlight/native-unix/wayland-fixture`.
Its [kernel startup](../../kernel/src/main.rs) is debug-only. It advertises
`wl_compositor`, `wl_shm` and `xdg_wm_base` with an optional pointer
test path. A normal release Wayland endpoint and Qt protocol coverage
remain unqualified. Sunlight Display owns the native window and compositor
state. No changes were made to kernel dispatch, VFS, the compositor or
the fixture.

## Ordinary release guest

| Check | Result | Observation |
| --- | --- | --- |
| Original candidate staging | FAIL | `stage_qalculate.py` stopped because the original `target/helios-qalculate` snapshot was absent. |
| Artifact inventory | PARTIAL | Recovered the manifest, same-version Qt runtime and Wayland plugins, and matching-version libqalculate metadata. The original executable and snapshot are still missing. |
| Release build and authenticated desktop | PASS | Built with `cargo build --locked --offline --release -p sunlight-kernel`. Booted the release ELF with OVMF and 2-vCPU QEMU TCG, without a guest disk or NIC. SessionD authenticated root and activated the desktop. |
| Theme directory | PASS | The authenticated native TTY reported `/root/.theme/sunlight-theme/qt` as a directory with mode `0700` and UID 0 after desktop startup. |
| Qalculate execution | BLOCKED | The authenticated guest reported the manifest's executable path absent. No Qalculate process was started. |
| Guest GNU loader, shared libraries, mmap, Qt platform initialization and Wayland | NOT_RUN | The Qalculate payload was unavailable. |

Build, media digests, serial and QMP evidence are under
`target/helios-qt-01/`. The real guest
[desktop capture](../../target/helios-qt-01/guest-final/authenticated-desktop.png)
and [directory verification capture](../../target/helios-qt-01/guest-final/theme-directory.png)
show the native session and filesystem check. The kernel SHA-256 was
`8008885cfa941dceaa02bbefc6d3848f872e9f554be9bf7ab70584a9fb064b2e`.

## Theme qualification

The [Sunlight Theme layout](../apps/sunlight-theme.md) describes the
per-account resources, the trusted Qt install location and fallback. The
host probe ran with the offscreen platform against the recovered Qt 6.12.0
package and separately against host Qt 6.12.1. Both runs loaded the QPA
plugin through Qt discovery with independent temporary home directories.

| Check | Result | Observation |
| --- | --- | --- |
| Host Qt defaults | PASS | Dark window `#121214`, light window `#f2f2f5`, native-derived panel colors, 13 px system font and Fusion style |
| Host explicit overrides | PASS | Explicit Windows style, window `#345678`, 21 px app font and label QSS `#123456`. The unmodified base role retained its Sunlight default. |
| Host missing directory, missing palette and malformed palette | PASS | Each launched with the same palette, font and style as the Qt control. |
| Host home isolation | PASS | Dark, light, then dark again in separate Qt processes with the appropriate home. |
| Guest trusted Qt binding and theme behavior | BLOCKED | No ordinary release Qt runtime activation or confirmed Qalculate process. |
| Qalculate launch with and without theme | NOT_RUN | — |
| Qalculate launcher, Search, window management, keyboard, mouse, basic and scientific calculations, exit and settlement | NOT_RUN | — |
| Qalculate guest screenshots | NOT_RUN | — |

CMake installed the Qt 6.12.0 build to the local trusted-runtime staging
layout under `target/helios-qt-01/qt-6.12.0-staging/plugins/platformthemes/`.
`libsunlightplatformtheme.so` is 37,976 bytes with SHA-256
`fad2d168c24f8220caf742546c52ea57b181c687eafed8affeca5aa440c2cfe3`.
Guest deployment and child-local runtime selection remain pending.
Both unchanged ownership guards, `--check` and `--no-growth`, passed with
zero findings.
