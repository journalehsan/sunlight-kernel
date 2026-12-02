# Helios subprocess path resolution and Chromium build scope

Source review of the working tree at the time of writing. **No guest run was
made for this note.** Everything below is a reading of the current kernel,
compat layer and Ring-3 VFS service. Where a behaviour is only reachable in a
feature-gated build, the feature is named.

## Short answer

Helios has no `fork`. `fork(2)` and `vfork(2)` fail closed with `ENOSYS`;
`clone(2)` accepts thread groups only. So "subprocess" in the POSIX sense does
not exist. What exists is:

- in-place image replacement through `execve(2)`, which keeps the calling PID,
  the VFS namespace binding and the working directory;
- child creation through the tagged native `spawn` syscall, which stock musl
  does not call.

Path resolution for both is done by the Ring-3 VFS service, not by the kernel,
except for kernel-embedded applet images, which short-circuit before the
service is consulted.

## Why fork cannot work today

- [`sys_fork`](../../kernel/src/arch/x86_64/syscall.rs#L3729) returns
  `linux_errno(38)` for Helios and `u64::MAX` otherwise. It records the
  rejection through `note_unsafe_fork_rejected`.
- [`fork_current_process`](../../kernel/src/process/fork.rs#L12) is a stub that
  returns `ForkError::Unsupported` before touching state; the comment requires
  independently owned page tables and user frames first.
- `vfork` translates to internal 1015, which is
  [`reject_linux_address_space_duplication("vfork")`](../../kernel/src/arch/x86_64/syscall.rs#L1435)
  and also returns `ENOSYS`.
- `clone` goes to [`sys_linux_clone`](../../kernel/src/arch/x86_64/syscall.rs#L3758).
  [`validate_thread_flags`](../../compat-linux/src/clone.rs#L39) requires
  `CLONE_VM | CLONE_FS | CLONE_FILES | CLONE_SIGHAND | CLONE_THREAD`, so only
  thread groups are admitted. A clone without `CLONE_VM` is rejected as
  `Unsupported` and becomes `ENOSYS`.

This is why Git reports "cannot fork() for maintenance" and why full guest
`fsck` stays blocked. A stock musl `posix_spawn`, `system`, `popen` or
`fork`+`exec` sequence cannot create a Helios child.

The only child-creation path is the native `spawn` syscall (39). A Helios
process can reach it by setting `NATIVE_SYSCALL_TAG` (`1 << 63`) on the syscall
number; the dispatcher strips the tag and clears the Linux personality for the
call ([`syscall.rs:673`](../../kernel/src/arch/x86_64/syscall.rs#L673),
[`ipc/src/lib.rs:36`](../../ipc/src/lib.rs#L36)). Nothing in stock musl does
this, so a Helios binary must opt in explicitly.

## How `execve` resolves a path

The Linux `execve` number (59) translates to `SUN_EXEC` (31) and enters
[`sys_exec`](../../kernel/src/arch/x86_64/syscall.rs#L4136). Resolution happens
in [`executable_bytes`](../../kernel/src/arch/x86_64/syscall.rs#L4531):

1. **Embedded images win.** In the default build (`vfs_c2k2b2_candidate`, which
   enables `vfs_c2j3a_candidate`) the first check is
   [`embedded_bytes_for_path`](../../kernel/src/process/spawn.rs#L1914). Paths
   such as `/bin/sh`, `/bin/ls`, `/usr/bin/cat` and the other applets are served
   from kernel `.rodata` and never reach the service.
2. **Everything else is an authenticated VFS acquisition.** The kernel builds a
   restartable `executable::Source` and drives it with
   [`vfs_file_call`](../../kernel/src/arch/x86_64/syscall_executable.rs#L106).
3. **Admission is checked before every step.** `executable::admission` captures
   the caller identity from the scheduler and requires a matching live
   `caller_receipt`
   ([`executable.rs:54`](../../kernel/src/ipc/vfs_registration/executable.rs#L54)).
   No receipt means `-EPERM`, not a kernel fallback.
4. **The service opens with `OPEN_EXECUTABLE`.** The request carries the caller
   token and the path
   ([`executable.rs:106`](../../kernel/src/ipc/vfs_registration/executable.rs#L106)).
   The service resolves it beneath the caller's retained root and directory
   handle, applies read/execute permission checks, and returns the bytes
   ([`resolve_path`](../../services/vfs_server/src/directory.rs#L306),
   [`open_file`](../../services/vfs_server/src/directory.rs#L364)).
5. **The image is validated before teardown.** `parse_elf_header` runs first, so
   `exec /etc/passwd` fails without destroying the caller.

### Which paths reach the service

[`executable::route`](../../kernel/src/ipc/vfs_registration/executable.rs#L35)
decides:

| Build / state | Absolute path | Relative path |
| --- | --- | --- |
| `vfs_file_routed` (default build) | sent to the service unchanged | sent unchanged; the service resolves it against its retained directory handle |
| legacy, absolute | only if under `/root/Downloads` | — |
| legacy, relative | joined with the kernel's `process.cwd`, then must be under `/root/Downloads` | same |

`SERVICE_DOWNLOADS` is `/root/Downloads`
([`sunlight-fs/src/path.rs:3`](../../sunlight-fs/src/path.rs#L3)). In the default
build `init` and every published child set `vfs_file_routed`, so the
`/root/Downloads` prefix test is bypassed and the whole namespace belongs to the
service
([`main.rs:986`](../../kernel/src/main.rs#L986),
[`spawn.rs:951`](../../kernel/src/ipc/vfs_registration/spawn.rs#L951)).

### What survives the image swap

- The PID, the scheduler slot and the kernel `process.cwd` are reused.
- `capture_vfs_inheritance` snapshots the namespace binding before teardown and
  `provision_vfs_inheritance` re-binds the new image to it afterwards
  ([`syscall.rs:4278`](../../kernel/src/arch/x86_64/syscall.rs#L4278),
  [`syscall.rs:4422`](../../kernel/src/arch/x86_64/syscall.rs#L4422)). The new
  caller identity has a new address-space generation, so this re-bind is what
  keeps relative paths and the retained cwd valid after `execve`.
- Non-`CLOEXEC` service descriptors are rekeyed through
  `transfer_vfs_file_owner`; `CLOEXEC` handles are closed.
- `exec` is refused while the address space has borrowers, and refused outright
  after a root rebase (`vfs_root_rebased`).

### Error reporting gap

`sys_exec` returns `u64::MAX` for "not found", "not an ELF" and "rejected". For
a Helios caller that is `-EPERM` (`-1`), not `-ENOENT` or `-EACCES`
([`syscall.rs:4242`](../../kernel/src/arch/x86_64/syscall.rs#L4242)). Bad user
pointers do convert correctly through `user_memory_failure`. Any Helios
diagnostic that distinguishes "missing binary" from "permission denied" for
`execve` is therefore relying on the serial line, not the errno.

## How `openat` resolves a path

[`sys_linux_openat`](../../kernel/src/arch/x86_64/syscall.rs#L7899) has two
modes:

- a retained service descriptor (`dirfd` with a token) resolves relative names
  against that descriptor at the service;
- otherwise [`linux_at_path`](../../kernel/src/arch/x86_64/syscall.rs#L8008)
  joins `AT_FDCWD` relative names with the kernel cwd
  ([`resolve_current_path`](../../kernel/src/arch/x86_64/syscall.rs#L1703)) and
  validates the result.

[`open_resolved_path`](../../kernel/src/arch/x86_64/syscall.rs#L6329) then
routes to the service when `vfs_file_routed` is set, when the cwd is the
Downloads mount, or when the path is under `/root/Downloads`. A routed build
with no matching route returns `-EIO`, so there is no silent kernel filesystem
fallback for ordinary file opens.

`chdir` is a coordinated transition: the service authenticates the new
directory, the kernel commits `process.cwd` and the routing flags in the same
publication step
([`chdir.rs:706`](../../kernel/src/ipc/vfs_registration/chdir.rs#L706)).

## Chromium for `x86_64-linux-musl`

A minimal `args.gn` is worth having as a build-scope artifact. It is not enough
to produce a browser that runs on Helios today, and the gap is in the runtime,
not in the GN flags.

### Blocking runtime gaps

| Requirement | Current Helios state |
| --- | --- |
| `fork` / zygote | `ENOSYS`; only thread `clone` exists |
| File-backed `MAP_SHARED` | `translate_mmap_flags` admits only `MAP_SHARED` alone or `MAP_PRIVATE`; the native mmap path rejects `fd != -1` ([`compat-linux/src/lib.rs:493`](../../compat-linux/src/lib.rs#L493)) |
| `sendmsg`/`recvmsg` + `SCM_RIGHTS` | no translation arm; `ENOSYS` ([wayland readiness audit](../audit/helios-wayland-readiness.md)) |
| Display | no X11, Wayland or DRM backend; the native route is SGP to `sunlight-display` |
| Sandbox | no namespaces, seccomp or user namespaces |

With `--single-process --no-zygote` the fork requirement disappears, but shared
memory and the display backend remain. A build-only artifact is still useful:
it fixes the dependency surface and makes the remaining work measurable.

### Proposed `args.gn` (build scope, unverified)

```gn
is_debug = false
is_component_build = false
is_official_build = false
symbol_level = 0
dcheck_always_on = false
treat_warnings_as_errors = false

target_os = "linux"
target_cpu = "x64"

is_clang = true
use_lld = true
use_custom_libcxx = true
use_sysroot = false

use_glib = false
use_gtk = false
use_dbus = false
use_udev = false
use_x11 = false
use_cups = false
use_nss_certs = false
use_kerberos = false

use_ozone = true
ozone_platform_headless = true
ozone_platform_x11 = false
ozone_platform_wayland = false
ozone_platform_drm = false
enable_wayland_server = false

use_alsa = false
use_pulseaudio = false
enable_ffmpeg = false
enable_webrtc = false
rtc_use_pipewire = false

use_seccomp_bpf = false
```

Two caveats belong with the file:

- `use_custom_libcxx = true` requires a libc++ built against musl headers. The
  host `musl-gcc` wrapper has no musl `libstdc++` or libc++, so a real build
  needs an Alpine sysroot or a clang configured for `x86_64-linux-musl`. The
  existing Helios C/C++ builds use static `musl-gcc` and do not cover C++.
- `gn` is not installed on this host; only `ninja`, `clang` and `musl-gcc` are.
  A checkout plus `depot_tools` is required before these args can even be
  evaluated.

The flags above should be re-checked against the exact Chromium revision,
because GN argument names move between milestones.
