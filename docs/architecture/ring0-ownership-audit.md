# SunlightOS privilege boundary audit — 2026-12-19

Source review of the working tree based on `332d37c54`, including local edits.
Scope: ordinary x86_64 startup, selected native and Helios syscall paths and
their service counterparts. This is a responsibility audit, not a runtime
trace, a full symbol census or a claim that a device was present.

The criterion is SunlightOS's [service ownership model](ownership-boundaries.md):
move product decisions and protocol interpretation to the process that owns
the resource. Keep authority checks and operations requiring privileged CPU
state in the kernel. Driver placement is a design choice; moving a driver
without controlling DMA does not establish memory isolation.

[build.sh](../../tools/build.sh#L166) retains the kernel's
[default feature](../../kernel/Cargo.toml#L857). Follow `vfs_c2k2b2_candidate`
through `vfs_c2j3a_candidate` to `vfs_c2i1_candidate`. The latter also enables
features named “test”; inspect individual guards. Historical C2K notes are
not proof of a second live root. Embedded ELF bytes are data until launched;
the kernel's choice of which image to launch is a different responsibility.

## Clear candidates for ring 3

| Work now done in ring 0 | Proposed owner and boundary |
| --- | --- |
| [Spawn](../../kernel/src/arch/x86_64/syscall.rs#L5316) consults a [path and UID table](../../kernel/src/arch/x86_64/syscall.rs#L5709) for service lookup rights, including Voice Recorder, Control Panel and administrative tools. [Embedded lookup](../../kernel/src/process/spawn.rs#L1951) knows command aliases. | Have trusted launch policy select an approved profile and resolve ordinary aliases. Keep the bootstrap image set, verified image identity, caller and UID checks, grant ceilings, issuance and exec revocation in ring 0. Lookup permission alone is not consent to use a device. Never accept an arbitrary launcher-supplied rights mask. |
| [Spawn](../../kernel/src/arch/x86_64/syscall.rs#L5395) derives a TTY tab from numbered shell names. The [fallback environment](../../kernel/src/process/spawn.rs#L1849) chooses [home, shell, terminal and locale](../../kernel/src/process/env.rs#L27). | Let init and session startup supply defaults and the terminal broker request an authorized attachment. Preserve ordinary inheritance, tab generation, foreground ownership and PTY redirection. Bootstrap needs a minimal environment before session services exist. |
| [Procfs open](../../kernel/src/arch/x86_64/syscall_procfs.rs#L4) installs an open file under scheduler access. [Snapshot creation](../../kernel/src/linux_procfs.rs#L375) invokes [Linux text formatting](../../kernel/src/linux_procfs.rs#L440), including per-CPU rows and uptime. | Start with global uptime and CPU statistics in a VFS compatibility provider. Export bounded counters; format outside scheduler access. Keep identity, visibility and lifetime checks in ring 0. Mountinfo already obtains its payload via service observation. Preserve open-time snapshots and shared offsets. |
| [Helios socket dispatch](../../kernel/src/arch/x86_64/syscall.rs#L10427) creates route netlink endpoints. Ring 0 [parses requests](../../kernel/src/process/route_netlink.rs#L208) and [serializes link and address replies](../../kernel/src/process/route_netlink.rs#L254) from published network state. | Put Linux message handling beside [net_server](../../services/net_server/src/main.rs#L116). Retain FD rights, user copies, publisher identity and invalidation on provider replacement. Preserve sequence numbers, dump termination and short-buffer behavior. |
| [Boot](../../kernel/src/main.rs#L816) parses fstab. [Persistent mount logic](../../kernel/src/persistent_boot_mount.rs#L311) knows targets, private owners, automatic selection and readiness. [Init](../../services/init/src/main.rs#L391) already invokes storagectl, and [VFS](../../services/vfs_server/src/main.rs#L834) parses boot entries. | Consolidate ordinary source selection and target policy in storagectl/VFS. Distinguish early controller exclusion, root setup and later persistent publication. Keep trusted boot constraints, extent bounds, parent fencing, lease exclusivity and authenticated readiness until equivalent enforcement is demonstrated. |

## Hardware work, conditional on device and configuration

| Kernel path | Candidate split |
| --- | --- |
| [USB probe](../../kernel/src/usb_storage.rs#L395) → [xHCI enumeration](../../kernel/src/usb_xhci.rs#L361) → [disk initialization and partition discovery](../../kernel/src/usb_storage.rs#L506). | Highest priority hardware consolidation. Extend the [existing USB owner](../../services/sunlight-usb-mouse/src/usb_mouse.rs#L204) for controller queues, descriptors, BOT and SCSI. The direct QEMU path is [opt-in](../../kernel/src/usb_storage.rs#L18) and boot-dependent. Do not retire the incumbent on that evidence. Require one owner per controller, proven DMA settlement, disconnect handling and boot-media support. |
| [VirtIO block and partition discovery](../../kernel/src/main.rs#L2501) and [registry](../../kernel/src/storage.rs#L42). | Move partition interpretation to a storage provider before moving queues. Preserve trusted partition identity for protected volumes; range checks alone cannot authenticate a PARTUUID. Keep physical bounds and overlapping lease checks independent of the provider. |
| [NIC setup](../../kernel/src/main.rs#L1354) and [frame TX/RX](../../kernel/src/arch/x86_64/syscall.rs#L14180) operate VirtIO-net or VMXNET3. | A device service can own rings and completion processing behind the current frame interface. TCP/IP already runs in net_server. Measure throughput and CPU cost with batching before cutover. |
| [VirtIO GPU](../../kernel/src/main.rs#L1426), [VMware SVGA](../../kernel/src/main.rs#L1615), [frame completion](../../kernel/src/arch/x86_64/syscall/gpu_frame.rs#L119) and [cursor commands](../../kernel/src/arch/x86_64/syscall.rs#L17019). | Move device commands and queue management to a display backend. Keep early console, mapping permissions and backing lifetime enforcement. Verify scanout, cursor, reset and frame latency independently of desktop composition. |
| [Mouse initialization syscall](../../kernel/src/arch/x86_64/syscall.rs#L15663) runs [Synaptics and TrackPoint negotiation](../../kernel/src/arch/x86_64/mouse.rs#L352). | Move model-specific sequences to sunlight-mouse using serialized controller transactions. Keep shared keyboard/mouse port arbitration and IRQ delivery. |

Lower priority: [SMBIOS public identity decoding](../../kernel/src/smbios.rs#L111)
could use a bounded, filtered firmware view in deviced. Keep early hardware
consumers and private firmware fields protected. [Boot splash](../../kernel/src/main.rs#L547)
precedes services; simplify it only if a later presenter can take over reliably.

## Suggested sequence and acceptance

1. Pilot procfs uptime and CPU rendering. Compare bytes, repeated partial
   reads, seek, dup and provider loss. Verify no service wait holds the
   scheduler lock. This tests delegation without changing device authority.
2. Move route reply formatting and session defaults independently. Compare
   network state across restart and terminal behavior across nested shells.
3. Inventory launch profiles and mount decisions in observation mode. Require
   parity for allowed and denied cases before changing authority or boot gates.
4. Qualify USB and other drivers per device. Require bounded MMIO/IRQ access,
   DMA containment or mediated submissions, revocation and safe recovery on
   owner death. Keep unresolved DMA buffers pinned. Never run two owners.

Keep interrupt entry, scheduling, page tables, faults, IPC transport, caller
authentication, capability enforcement and final process image commit in
ring 0. The runtime filesystem namespace, network stack, desktop composition,
audio mixing and service supervision already have ring-3 owners. Moving all
of Helios, VFS or networking as a unit would obscure these existing boundaries.
