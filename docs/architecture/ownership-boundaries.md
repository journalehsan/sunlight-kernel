# Kernel and user-space ownership

This source audit covers the November 28, 2026 working tree around
`d72ff2d3e`, including the VFS changes in progress. The ordinary build refers
to [`tools/build.sh`](../../tools/build.sh#L171) with its usual options. The
audit traces source paths and feature gates. It does not establish which image
is deployed or verify boot behavior.

| Subsystem | Kernel responsibilities | User-space responsibilities |
| --- | --- | --- |
| Core and service management | Scheduling, threads, virtual memory, interrupts, IPC transport, capability enforcement, and ELF loading. Boot starts `init`, `vfs_server`, and `tty_server` as ring-3 processes. | `init` runs name registration and starts base services. `sunlightd` supervises and activates daemons. [Kernel boot](../../kernel/src/main.rs#L937) · [Init](../../services/init/src/main.rs#L28) · [Service supervisor](../../services/sunlightd/src/supervisor.rs) |
| VFS and filesystems | The ordinary build creates `KERNEL_VFS` over initramfs and can mount boot FAT. The protected-boot candidate still constructs a kernel VFS and skips its boot FAT mount path. | `vfs_server` creates a separate namespace using the shared `sunlight-fs` code. The protected candidate routes protected boot I/O to the service over kernel-mediated block leases. [Kernel VFS](../../kernel/src/main.rs#L2736) · [Service VFS](../../services/vfs_server/src/main.rs#L247) · [Protected boot](../filesystems/vfs-protected-boot-settlement.md) |
| Networking | VirtIO-net and VMXNET3 initialization, DMA queues, and frame TX/RX. The kernel also owns Unix sockets, route netlink, and native IPv4 stream FD placeholders. The Helios socket handler accepts Unix streams and route netlink and rejects `AF_INET`. | `net_server` runs the `smoltcp` TCP/IP stack over the kernel frame interface. Native libc bridges IPv4 stream FDs to that service. `networkd` and `resolved` handle network configuration and resolution. [NICs](../../kernel/src/main.rs#L3195) · [Network stack](../../services/net_server/src/main.rs#L116) · [Libc bridge](../../sunlight-libc/src/net_bridge.rs) · [Helios sockets](../../kernel/src/arch/x86_64/syscall.rs#L10528) |
| Block and USB | VirtIO block setup and transport. A kernel xHCI implementation drives USB mass storage and can reserve its controller against user-space access. | `vfs_server` can operate over leased block devices. `sunlight-usb-mouse` has a separate xHCI implementation using mapped MMIO and DMA. [VirtIO block](../../kernel/src/main.rs#L2347) · [Kernel USB storage](../../kernel/src/usb_storage.rs) · [User-space USB mouse](../../services/sunlight-usb-mouse/src/usb_mouse.rs) |
| PS/2 and terminals | PS/2 initialization, interrupts, raw-byte routing, and per-tab TTY rings. | Keyboard and mouse services decode input. `tty_server` handles terminal behavior and `pty_server` brokers PTYs. [IRQ routing](../../kernel/src/arch/x86_64/interrupts.rs#L1514) · [TTY rings](../../kernel/src/process/tty_io.rs) · [Init](../../services/init/src/main.rs#L28) |
| Graphics and audio | Boot framebuffer, splash, VirtIO GPU initialization and commands, and VMware SVGA support. Kernel hardware-access primitives include DMA allocation. | `sunlight-display` handles desktop composition and presentation. `sunlight-audiod` drives ES1371 and HDA and mixes audio. [Graphics boot](../../kernel/src/main.rs#L1413) · [GPU calls](../../kernel/src/arch/x86_64/syscall.rs#L16732) · [Audio probe](../../services/sunlight-audiod/src/main.rs#L97) |
| Helios | ELF personality selection, Linux syscall dispatch and process state, synthetic procfs, and Linux ABI handling for signals, futexes, sockets, and FDs. The kernel links `compat-linux`. | Linux applications and runtimes execute in ring 3. Operations such as protected VFS I/O reach user-space services where explicit routing exists. [Kernel dependencies](../../kernel/Cargo.toml) · [ELF classification](../../kernel/src/process/elf_loader.rs#L1030) · [Linux process state](../../kernel/src/process/mod.rs#L78) · [Procfs](../../kernel/src/linux_procfs.rs) |
| Time, power, entropy, and swap | Clock hardware and timer interrupts, ACPI and thermal hardware access, entropy generation, and zram/swap mechanics. | Time, timezone, timer, power, thermal, and random services expose interfaces or implement policy. `sunlight-swapd` sets boot swap policy, with reclaim and swap-in handled by the kernel. [Boot initialization](../../kernel/src/main.rs#L631) · [Entropy](../../kernel/src/entropy.rs) · [Swap policy](../../services/sunlight-swapd/src/main.rs#L15) |

## Ownership checks for new work

- **VFS has two live namespace instances.** Trace boot, native and Helios
  syscalls, and existing FDs before changing routing. Record which build enables
  each path. The ordinary build does not enable `vfs_c2j3a_candidate`.
  [VFS migration](../filesystems/userspace-vfs-migration.md)
- **xHCI has two controller implementations.** Check both before changing USB
  controller setup, reset, enumeration, or DMA ownership. The kernel path
  supports mass storage and the ring-3 path supports USB mouse.
  [Kernel xHCI](../../kernel/src/usb_xhci.rs) · [USB mouse xHCI](../../services/sunlight-usb-mouse/src/usb_mouse.rs)
- **Networking splits transport from hardware.** Extend `net_server` for
  TCP/IP behavior and the existing kernel interface for privileged NIC access.
  Trace libc and Helios separately when changing socket behavior.
- **Helios places Linux ABI handling in ring 0.** Check whether a syscall can
  reuse an existing native mechanism or delegate to the service that owns the
  resource before adding new compatibility state.

Follow the runtime entry point, Cargo dependencies, boot flags, and IPC calls
to find the owner. Directory names alone are insufficient. The top-level
`drivers/` crate is a stub, while actual drivers sit in the kernel, shared
crates, and service binaries. [Driver crate](../../drivers/src/lib.rs)
