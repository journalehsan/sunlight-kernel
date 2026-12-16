# Kernel and user-space ownership

The [authenticated desktop Wayland endpoint](../apps/helios-qt-production-wayland.md)
uses sessiond for service lifetime, VFS for the private runtime directory,
the ring-3 Wayland process for protocol handling, and display for presentation.
The kernel authenticates socket admission against the existing Account session
and embedded service identity.
Display owns physical input routing and native focus, resize, and close
requests. The Wayland listener polls only its own windows and converts
their native snapshots and lifecycle notifications to client protocol
events. The listener owns the XKB keymap and uses the existing anonymous
file and descriptor-transfer mechanisms to publish it. Native access to
the memfd creation and sizing operations requires the live, authenticated
Wayland service identity.

This source audit covers the November 28, 2026 working tree around
`d72ff2d3e`, including the VFS changes in progress. The ordinary build refers
to [`tools/build.sh`](../../tools/build.sh#L171) with its usual options. The
audit traces source paths and feature gates. It does not establish which image
is deployed or verify boot behavior.

| Subsystem | Kernel responsibilities | User-space responsibilities |
| --- | --- | --- |
| Core and service management | Scheduling, threads, virtual memory, interrupts, IPC transport, capability enforcement, and ELF loading. Boot starts `init`, `vfs_server`, and `tty_server` as ring-3 processes. | `init` runs name registration and starts base services. `sunlightd` supervises and activates daemons. [Kernel boot](../../kernel/src/main.rs#L937) · [Init](../../services/init/src/main.rs#L28) · [Service supervisor](../../services/sunlightd/src/supervisor.rs) |
| VFS and filesystems | The kernel starts immutable bootstrap images, validates block extents and provides authenticated transport and block leases. Legacy consumers and historical fixtures remain in the strict inventory. | `vfs_server` owns the runtime namespace, validates FAT during attachment and owns persistent file descriptions. [Bootstrap retirement](../filesystems/vfs-early-bootstrap-dependency-retirement.md) |
| Networking | VirtIO-net and VMXNET3 initialization, DMA queues, and frame TX/RX. The kernel also owns Unix sockets, route netlink, and native IPv4 stream FD placeholders. The Helios socket handler accepts Unix streams and route netlink and rejects `AF_INET`. | `net_server` runs the `smoltcp` TCP/IP stack over the kernel frame interface. Native libc bridges IPv4 stream FDs to that service. `networkd` and `resolved` handle network configuration and resolution. [NICs](../../kernel/src/main.rs#L3195) · [Network stack](../../services/net_server/src/main.rs#L116) · [Libc bridge](../../sunlight-libc/src/net_bridge.rs) · [Helios sockets](../../kernel/src/arch/x86_64/syscall.rs#L10528) |
| Block and USB | VirtIO block setup and transport. A kernel xHCI implementation drives USB mass storage and can reserve its controller against user-space access. | `vfs_server` can operate over leased block devices. `sunlight-usb-mouse` has a separate xHCI implementation using mapped MMIO and DMA for Boot Mouse and Boot Keyboard root devices. The keyboard service merges authenticated USB snapshots with its independent PS/2 state before publishing canonical input. [VirtIO block](../../kernel/src/main.rs#L2347) · [Kernel USB storage](../../kernel/src/usb_storage.rs) · [User-space USB mouse](../../services/sunlight-usb-mouse/src/usb_mouse.rs) |
| PS/2 and terminals | PS/2 initialization, interrupts, raw-byte routing, and per-tab TTY rings. | Keyboard and mouse services decode input. `tty_server` handles terminal behavior and `pty_server` brokers PTYs. [IRQ routing](../../kernel/src/arch/x86_64/interrupts.rs#L1514) · [TTY rings](../../kernel/src/process/tty_io.rs) · [Init](../../services/init/src/main.rs#L28) |
| Graphics and audio | Boot framebuffer, splash, VirtIO GPU initialization and commands, and VMware SVGA support. Kernel hardware-access primitives include DMA allocation. | `sunlight-display` handles desktop composition and presentation. `sunlight-audiod` drives ES1371 and HDA and mixes audio. [Graphics boot](../../kernel/src/main.rs#L1413) · [GPU calls](../../kernel/src/arch/x86_64/syscall.rs#L16732) · [Audio probe](../../services/sunlight-audiod/src/main.rs#L97) |
| Helios | ELF personality selection, Linux syscall dispatch and process state, synthetic procfs, and Linux ABI handling for signals, futexes, sockets, and FDs. The kernel links `compat-linux`. | Linux applications and runtimes execute in ring 3. Operations such as protected VFS I/O reach user-space services where explicit routing exists. [Kernel dependencies](../../kernel/Cargo.toml) · [ELF classification](../../kernel/src/process/elf_loader.rs#L1030) · [Linux process state](../../kernel/src/process/mod.rs#L78) · [Procfs](../../kernel/src/linux_procfs.rs) |
| Time, power, entropy, and swap | Clock hardware and timer interrupts, ACPI and thermal hardware access, entropy generation, and zram/swap mechanics. | Time, timezone, timer, power, thermal, and random services expose interfaces or implement policy. `sunlight-swapd` sets boot swap policy, with reclaim and swap-in handled by the kernel. [Boot initialization](../../kernel/src/main.rs#L631) · [Entropy](../../kernel/src/entropy.rs) · [Swap policy](../../services/sunlight-swapd/src/main.rs#L15) |

## Ownership checks for new work

- **VFS runtime authority defaults to Ring 3.** Trace boot, native and Helios
  syscalls, and existing FDs before changing routing. The unchanged strict
  ownership guard reports zero findings after
  [C2K6E](../filesystems/vfs-final-residual-ownership-retirement.md).
  [VFS migration](../filesystems/userspace-vfs-migration.md)
- **xHCI has two controller implementations.** Check both before changing USB
  controller setup, reset, enumeration, or DMA ownership. The kernel path
  supports mass storage and the ring-3 path supports USB Boot Mouse and Boot Keyboard. No live shared-controller transport connects it to kernel storage.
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

The migrated KV daemon owns record replay and key ACLs in Ring 3. It uses
VFS-owned private logs on the root tmpfs or the protected FAT attachment.
The kernel supplies embedded-image attestation and file continuation
transport. VFS owns backend selection checks, path access and file
descriptions. [KV storage contract](../filesystems/vfs-persistent-kv-migration.md)

The [private user-data attachment](../apps/helios-git-authorized-user-storage.md)
uses the same management capability, GPT extent validation, authenticated
prepare/publish transaction and lease lifecycle as other StorageCtl mounts.
The boot configuration supplies the PARTUUID, target and UID. The kernel
binds those values to the authenticated request and admitted lease.
`vfs_server` owns publication, UID checks, effective FAT permissions and
withdrawal. The private policy lives on the committed backend and ends
with that incarnation. Protected boot and trusted state use their
existing authorization paths.

The [coordinated caller candidate](../filesystems/vfs-ordinary-caller-routing-retirement.md)
sets ordinary file and stat routing when the kernel publishes a child with
an authenticated retained namespace. VFS owns pathname resolution,
namespace mutations, and open descriptions for those callers. At C2K3,
executable acquisition outside Downloads and some mount observation and
mapping paths still depended on the kernel namespace. The production
configuration continues to use the legacy root.

[VFS-C2K4](../filesystems/vfs-coordinated-production-root-cutover.md)
extends the existing coordinated route to init's ordinary file I/O,
configured first-parent VirtIO handoff, service-only mount inventory,
mutable executable acquisition beyond Downloads, and release private
mapping population. Init waits for required fstab publication before
starting base services. The production route still reaches
`init_kernel_vfs` and `storage::mount`. The exact strict and no-growth
inventories and hardware activation blockers are recorded in the
[C2K4 results ledger](../filesystems/vfs-coordinated-production-root-cutover-results.json).

[VFS-C2K4B](../filesystems/vfs-legacy-mount-observation-retirement.md)
retires direct kernel filesystem observation for Linux mountinfo and
statfs. The kernel owns Linux formatting, process identity and authenticated
transport. VFS owns the committed topology and capacity sample. Production
activation remains gated while legacy FAT construction and private mapping
population remain.

[VFS-C2K4D](../filesystems/vfs-legacy-descriptor-producer-retirement.md)
excludes legacy generic OPEN, runtime FAT attachment and private mmap
population from the coordinated build. These ownership paths remain in
the ordinary build, so the source inventory and production activation
verdict are unchanged.

[VFS-C2K6](../filesystems/vfs-strict-ownership-closure.md) removes the
remaining kernel namespace read for executable acquisition. The kernel
still loads immutable embedded images; mutable acquisition uses the existing
authenticated service route. Strict ownership and guarded boot remain open
gates while the other legacy consumers and early FAT accesses remain.

[HELIOS-QT-14](../apps/helios-qt-runtime-generation.md) adds a local Ring 3
VFS primitive for publishing a sealed tmpfs inode. The VFS owns publication,
name resolution and descriptor retention. Release publication authorization
and generation-specific VM retention are outstanding; no new Ring 0
filesystem or deployment owner is introduced.

[HELIOS-QT-28](../apps/helios-qt-physical-backing-acquisition.md) retains
physical frames behind an authenticated sealed-range hold. VFS selects and
holds the original provider slots. Only the kernel walks the registered
service image's page tables and takes PMM references; the same publication
owns those references and the subsequent acknowledged VFS release.

[HELIOS-QT-29](../apps/helios-qt-vm-backing-lifetime.md) transfers the
acquisition to read-only user mappings. The address-space ledger determines
when the last range disappears; the kernel then drops the retained frames
and queues release on the original registration. VFS still owns the sealed
inode, generation, provider slots and release acknowledgement.

[HELIOS-QT-15](../apps/helios-qt-authenticated-publication.md) connects the
bootstrap init image to sealed publication through the authenticated file
channel. Ring 3 selects the release resource and verifies the staged inode
against its pinned digest. The kernel authenticates the bootstrap caller,
descriptor authority and completion. VM generation retention remains open.

[HW-USB-06](../drivers/hw-usb-06-qualification.md) adds an opt-in initial
controller grant for the Q35 qualification topology. Ring 0 checks boot
dependencies and initial PCI/controller state, excludes the incumbent probe,
authenticates the embedded controller process, and retains the grant's DMA
frames. The Ring 3 owner configures slots and endpoints and runs HID and
read-only Mass Storage over the same event ring. The incumbent Ring 0 storage
path still supplies boot configurations that depend on it.

[HW-USB-07](../drivers/hw-usb-07-qualification.md) adds an opt-in read-only
diagnostic IPC endpoint to the direct Ring 3 USB owner. Ring 0 authenticates
the current IPC caller and its live account session against the original
controller grant. Ring 3 owns per-client device capabilities, BOT requests,
result buffering, data copying and media generations. The endpoint supplies
no VFS block registration path.

[HW-USB-09B](../drivers/hw-usb-09b-qualification.md) moves issuance for this
endpoint to the existing Ring 3 storage manager. The kernel authenticates
the pending client-to-provider-to-manager call chain. The manager owns the
bounded grant table; the provider enforces the resulting scope, retains
completed requests, and continues to own controller and DMA state.

[HW-USB-11B-2A-2](../drivers/hw-usb-11b-2a-2-qualification.md) keeps
terminal xHCI halt, reset, ring validation and mutation outcome in the
original Ring 3 owner. PCI configuration requires Ring 0. On the prepared
single-core Q35/TCG profile, the authenticated owner can use
`UsbStorageClient(OWNER_TERMINAL_FENCE)` during a live registered VFS
call to clear bus mastering or verify the fence for 00:04.0. The operation
cannot enable DMA, release memory or transfer authority. VFS still refuses
shutdown on an unresolved provider DMA obligation.

[HW-USB-11C-4E-4](../drivers/hw-usb-11c-4e-4-qualification.md) records
embedded native application provenance in the existing process record.
Only the loader sees the actual immutable ELF slice at VM commit and only
the scheduler owns the live process coordinates. The internal
`Process::observed_application` sample uses those coordinates under the
scheduler lock. SunApp retains resolution and alias handling in user space.
Shared labels are descriptive. No user-space authority, VFS interface,
service role or filesystem policy changes.
