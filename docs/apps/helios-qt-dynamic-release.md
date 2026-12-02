# HELIOS-QT-02 dynamic ELF release qualification

**Release dynamic ELF qualification failed before interpreter handoff.** The
authenticated SunlightOS release guest acquired the stamped Alpine musl probe
through Ring‑3 VFS. The loader rejected its PIE header with
`NotStaticExecutable` and spawn returned `ElfLoadFailed` before publishing a
child. The Alpine Qalculate candidate is staged and its host dependency
checks passed. Qalculate guest launch and theme activation remain blocked
on the minimal release probe.

## Alpine candidate and provenance

The candidate uses Alpine 3.24 x86_64 main and community packages from a single
retained pair of signed indexes. Alpine 3.24.4 provided the host build root.
The indexes were validated by `apk update`, byte-compared with the cached
copies, then used as local offline repositories. Alpine's `apk verify` reported
319 successful package signature checks. The package installation initially
needed a retry for the GCC and LLVM archives. Both installed on retry, and
the Alpine C, C++, Qt and theme build checks exercised the resulting toolchain.
The indexes, package archives, verification output, package solver result,
and dependency graph are retained under `target/helios-qt-02/alpine/`.
[Alpine v3.24 repositories](https://dl-cdn.alpinelinux.org/alpine/v3.24/)

| Input | Snapshot version |
| --- | --- |
| Qalculate Qt | `qalculate-qt 5.11.0-r0` |
| Qalculate library | `libqalculate 5.11.0-r0` |
| Qt app runtime and Wayland client plugins | `qt6-qtbase`, `qt6-qtbase-wayland`, `qt6-qtwayland` and `qt6-qtsvg` at `6.11.1-r0` |
| Runtime interpreter and C library | `musl 1.2.6-r3`, one object with the libc SONAME and an interpreter path at `/lib/ld-musl-x86_64.so.1` |

The signed Qalculate package supplies its upstream project, dependency
manifest and Alpine recipe commit
`8a32a8105616afc961b0e409116ee3f9a956f9fa`. Qalculate Qt is by Hanna Knutsson and
the recorded Alpine maintainer is Patrycja Rosa. Both Qalculate packages
declare GPL-2.0-or-later. The deposited per-file inventory records archive
hashes, package licenses, maintainers, upstream URLs, and original package
file paths. Retrieval of the pinned recipe text and upstream source archive
was unsuccessful. Complete copyright notices and corresponding source
collection for distribution remain open.
[Alpine recipe](https://gitlab.alpinelinux.org/alpine/aports/-/blob/8a32a8105616afc961b0e409116ee3f9a956f9fa/community/qalculate-qt/APKBUILD)
[Upstream Qalculate Qt](https://github.com/Qalculate/qalculate-qt)

| Qalculate artifact | SHA-256 |
| --- | --- |
| Signed Alpine package | `4f3e9695fafecf99e97fd441189592631a0e11599272a63668e6423ad38cf39b` |
| Pristine Alpine executable | `58c2c424fb1d79789323f56b5a475c8d64a3f527f78dee67b573ab86f00ff986` |
| Packaged executable | `28654b15b6ff7cc1cec7e95f0aa7848dd2473f57cbdab819149807d4f68643ac` |
| Alpine musl interpreter | `095b047c631447e4fa50401fa7ffce01f678587040d65ba18c574981dc630de5` |
| Alpine Qt Gui | `53d9ba68f048cf4d1b105ee53c675f86a023a3c3f010ec65971aeea80205c68f` |

The executable is an x86-64 PIE. Its `DT_NEEDED` entries are
`libQt6Widgets.so.6`, `libQt6Gui.so.6`, `libQt6Network.so.6`,
`libQt6Core.so.6`, `libqalculate.so.23`, `libstdc++.so.6`,
`libgcc_s.so.1` and `libc.musl-x86_64.so.1` in that order. The
version requirements are `Qt_6` for the four direct Qt dependencies,
`Qt_6.11` for Core, and `GCC_3.0` for libgcc. The transitive graph has no
`GLIBC_*` requirements. It includes the Wayland and XDG shell plugins, SVG
image and icon plugins, and the Sunlight platform theme plugin. Arch and
Alpine libraries were kept in separate staging roots.

The historical source build was Qalculate Qt 5.13.0 at commit
`04a765857db5ac9a3589340a53e25c92d693ab0a`. Its original executable and
digest remain unavailable. A verified Arch `qalculate-qt 5.13.0-1` package
and its pristine executable were recovered and retained separately. The
Arch package's `.BUILDINFO` lists Qt 6.11.2 at build time, whereas the
historical source build and recovered GNU runtime used Qt 6.12.0. The signed
distribution executable and the Alpine candidate are separate replacements
for the original build.
[Historical build recipe and replay](../audit/helios-qalculate.md)
[Arch package](https://man.archlinux.org/man/qalculate-qt.1.en)

## Closure comparison and host qualification

| Scope | Dependency objects | Regular-file bytes |
| --- | ---: | ---: |
| Historical Arch bundle with Wayland and XDG plugins | 78 | 122,816,354 for the full historical payload |
| Alpine with the same two plugin roots | 85 | 308,330,592 for ELF objects alone |
| Alpine staged candidate with SVG and theme plugins | 86 | 312,722,443 for the full staged payload |

The full Alpine graph contains 92 ELF objects including the entry and five
plugin roots, with 79 symlink hops. The larger payload is driven in particular
by Mesa's GL dependency chain, which includes 190,973,792 bytes of LLVM and
43,945,840 bytes of Gallium. Alpine's full package solver separately selected
133 APKs totaling 155,211,893 compressed bytes for
Qalculate, the distro Qt Wayland and SVG packages, and Liberation fonts.
This includes the package-declared Gnuplot helper. The trimmed SunApp contains
the selected ELF closure, Qalculate data and translations, a font, and
provenance. Plotting, final data-path binding, optional helpers, and
late-loaded graphics drivers remain outside the verified closure. Raster
Wayland over shared memory is the first rendering mode to evaluate once the
guest can launch Qt. The selected package's link-time GL dependencies still
resolve in that profile.

The isolated host loader resolved `libQt6Gui.so.6` from the staged Alpine
candidate. An Alpine musl helper bound both Wayland plugins, both SVG plugins,
and the Sunlight adapter with `RTLD_NOW` using only the staged libraries.
This retests Gui discovery on the host. The historical guest `libQt6Gui`
failure remains untested on release because the guest rejected the minimal
probe before the loader ran.

The adapter was rebuilt from the existing sources against Alpine Qt
`6.11.1-r0`, including that package's private QPA development headers.
Both existing CTest cases passed in the Alpine build root. The adapter hash
is `c31c31ae1f4cdf8cee9de431b986fa8752f70f2d4be665f166b85ee0b5670f57`.
The plugin is in the candidate's trusted runtime plugin tree. The established
per-user directory, palette fallback, explicit app overrides and Fusion
preference are unchanged. Guest activation and an actual Qt screenshot were
not reached. [Sunlight Theme integration](sunlight-theme.md)

## Marker contract and release handoff

The existing Btop and Git preparation flow uses
`tools/stamp_helios_elf.sh`. On the Alpine executable the helper changed
only byte 7 and bytes 9–14 of `e_ident`: Linux OSABI and `HLNX01`.
Every other byte matches the package executable, including the program
headers, interpreter string and dynamic table. The first read-only load
segment starts at file offset zero and contains those identification bytes.
The marker selects personality. Registered SunApp launch also requires
manifest validation, ownership, permissions, executability, and a no-follow
open. Qalculate's registry entry is fixture-gated. The standalone guest
control exercised normal authenticated spawn and did not add a registry
entry. [Launcher contract](../../sunlight-libc/src/sun_exec.rs)

- Ordinary spawn uses bounded, caller-bound executable snapshots through
  the authenticated Ring‑3 VFS continuation and checks launch authority.
  That continuation acquires a single launch image. The diagnostic loader
  takes the GNU interpreter from a build-time embedded resource selected by
  an exact path and feature. The musl interpreter path has no binding there.
  [Executable acquisition](../../kernel/src/arch/x86_64/syscall_executable.rs)
  [Diagnostic handoff](../../kernel/src/process/elf_loader.rs)
- The diagnostic handoff contains reusable planning and mapping mechanics.
  It bounds segment count, separates PIE and interpreter windows, checks
  the mapped program-header table and interpreter entry, and uses the
  existing page mapper and region ledger. It supplies the relocated app
  entry and phdr metadata, plus `AT_BASE`, to the aligned Linux startup
  stack and enters the interpreter. Stack setup supplies `AT_RANDOM`,
  `AT_EXECFN` and `AT_NULL`. The stage faults and fixture-specific
  relocation and TLS hooks are diagnostic. The fixed path and immutable
  interpreter input limit what the diagnostic build can map.
  [Image and stack construction](../../kernel/src/process/spawn.rs)
- The existing image transaction builds before publication and reclaims a
  failed image. An ordinary handoff still needs a validated interpreter
  source bound to the same launch and cancellation lifecycle as the app,
  with a tested two-image publication and rollback path. Removing the
  diagnostic gate alone cannot supply that contract. No production loader,
  syscall, or ownership code changed.
- Once a userspace interpreter runs, library opens and mappings must use
  the caller's existing Ring‑3 VFS descriptors and rights. The ordinary
  service-backed private mapping path currently limits each population span
  to 1 MiB. Alpine Qt Gui alone has an RX segment of `0x6b7dc1` bytes before
  page rounding. This is a source-derived constraint for a subsequent
  replay, whose first library failure is still unknown. No allocation
  limits or mapping permissions changed.
  [Service-backed mmap](../../kernel/src/process/mmap/service.rs)
- The Wayland compositor endpoint available to the historical Helios fixture
  is debug-only. Ordinary release transport and Qt protocol coverage are
  separately unqualified. [Wayland audit](../audit/helios-qt-01.md)

The host-only closure resolver was corrected to treat an explicit
`PT_INTERP` binding as a path. musl declares its libc SONAME even when
opened as an interpreter. The resolver still checks `DT_NEEDED` SONAMEs and
rejects an interpreter that requests another interpreter.

## Release evidence

The kernel was recompiled with
`cargo build --locked --offline --release -p sunlight-kernel` at
`ab185c8c94f538bc2671ae7d944819957c06553e` with the retained QT-01
worktree changes. The default features and the existing Limine UEFI boot
files were used. The ELF hash is
`8008885cfa941dceaa02bbefc6d3848f872e9f554be9bf7ab70584a9fb064b2e`
and the fresh ISO hash is
`8917cb509c896d51b7f1156e7b52bda95a9b700dab2bfe717eac3edf1e660083`.
Both QEMU runs used OVMF, two TCG vCPUs and no NIC. The probe replay added
disposable FAT media and used the normal authenticated TTY and auxiliary
mount. Evidence includes exact commands, build inputs, serial logs, media
digests and the captured rejection screen under `target/helios-qt-02/`.

| Check | Status | Evidence |
| --- | --- | --- |
| Authenticated desktop and Qt theme directory | PASS | Native session switched to desktop. Directory had UID 0 and mode 0700. |
| Ownership guards before and after | PASS | Both unchanged modes reported zero findings. |
| Host ELF, compatibility and resolver tests | PASS | 14 ELF, 32 compatibility and 8 resolver tests. |
| Minimal Alpine executable on host | PASS | Direct musl handoff, DSO symbol resolution, writable data, zeroed BSS, expected output and exit 42. Missing DSO gave exit 127. Missing interpreter produced ENOENT on execution. |
| Authenticated guest executable acquisition | PASS | Ring‑3 VFS exposed the root-owned 0755 file and delivered an 18,408-byte snapshot. |
| Ordinary release musl handoff | FAIL | `[EXEC] Linux ELF detected`, `[ELF] header rejected: NotStaticExecutable`, `[SYSCALL] spawn: load failed: ElfLoadFailed`. A follow-up authenticated stat succeeded and its child was reaped. |
| Guest DSO resolution, mappings, BSS, output, exit, settlement and missing-input controls | NOT_RUN | The minimal probe had no published child. Exact resource settlement for the rejected launch was not independently measured. |
| Qalculate guest execution and historical Gui retest | BLOCKED | No guest loader baseline or ordinary Qalculate registry entry. |
| Guest theme activation, Wayland scanout and screenshots | NOT_RUN | No Qt guest process or window. |
| Dedicated Btop, Git, persistent KV and storage-authorization suites | NOT_RUN | The release desktop and automatic auxiliary storage route were exercised. Runtime code was unchanged. |

Alpine is a verified host candidate for future musl handoff work. The
current Alpine Qt package closure increases the deployment footprint and
still requires bounded DSO mappings, runtime binding, and ordinary Wayland
service coverage. The first reproduced release failure is the static ELF
loader's PIE rejection after authenticated acquisition.
