# HW-USB-05 qualification

**PARTIAL**. The boot inventory and withdrawal contract are in the [architecture report](hw-usb-05-architecture.md). The code change in [kernel/src/usb_xhci.rs](../../kernel/src/usb_xhci.rs) hardens the incumbent driver's bounded halt and reset checks. It waits for readiness before operational writes, masks controller interrupt enables on halt, rejects inaccessible all-ones MMIO reads, and requires halted status after reset readiness. Authenticated controller grants and controller-wide filesystem withdrawal remain open.

| Milestone | Status | Evidence or blocker |
| --- | --- | --- |
| USB-BOOT-DEPENDENCY-INVENTORY | PASS | Source trace covers the bootstrap, legacy and C2I1 paths and identifies when a live USB parent, mount or lease changes the decision. |
| USB-DIRECT-USERSPACE-CLAIM | BLOCKED | Exclusive authenticated BDF grant and explicit pre-probe controller assignment are required. The legacy name-based grant lacks both lifecycle binding and DMA retention. |
| USB-VFS-WITHDRAWAL | PARTIAL | Attachment-level withdrawal exists. A controller-wide admission fence and exact-generation acknowledgement are still required. Protected and legacy mounts without equivalent proof remain blockers. |
| USB-CONTROLLER-QUIESCENCE | PARTIAL | Bounded hardware halt and reset checks strengthened. Planned endpoint and command settlement before controller halt is pending. |
| USB-DMA-SETTLEMENT | BLOCKED | Need platform drain proof and grant-owned frame retention across address-space teardown. Controller register observations alone do not prove this. |
| USB-EXCLUSIVE-HANDOFF | BLOCKED | No authenticated transition after filesystem withdrawal, hardware settlement and old MMIO revocation. |
| USB-HANDOFF-FAILURE-RECOVERY | BLOCKED | Generation-bound recovery, quarantine, owner exit and injected fault qualification depend on the grant lifecycle. |
| USB-MASS-STORAGE-BOT | BLOCKED | Portable BOT exists in the incumbent storage stack. Authoritative Ring 3 transport lacks the required bulk and interface lifecycle. |
| USB-MASS-STORAGE-SCSI-READ | BLOCKED | Ring 3 BOT and bounded transfer completion are prerequisites. |
| USB-USERSPACE-BLOCK-DEVICE | BLOCKED | Requires qualified read-only class transport and authenticated provider lifecycle. |
| USB-SAME-CONTROLLER-HID-STORAGE-READ | BLOCKED | The historical three-device run bound both HID devices and left storage unregistered. No Ring 3 storage requests could run concurrently with HID. |
| USB-SAME-CONTROLLER-HID-STORAGE-WRITE | BLOCKED | Read-only and ownership gates precede disposable writable qualification. |
| USB-STORAGE-REMOVAL | NOT_RUN | Unified storage removal during a pending read requires working Ring 3 transport. Historical incumbent-provider removal evidence is preserved. |
| USB-RESOURCE-LIFECYCLE | PARTIAL | Hosted event matching and incumbent block tests cover existing paths. Generation-bound stale completion, cancellation, timeout, repeated settlement, owner exit, DMA reclamation and 100 mixed transactions are pending. |
| USB-INPUT-REGRESSION | PARTIAL | Hosted HID tests pass. Historical native mouse and keyboard passes and the first 4-vCPU desktop failure remain recorded. |
| VFS-OWNERSHIP-GUARDS | PASS | Both strict and no-growth source checks report zero references and zero growth. The separate hosted VFS failure is recorded below. |
| ORDINARY-BOOT | PASS | Fresh diskless Q35 ISO and incumbent USB storage boots reached the desktop and ACPI S5 at 1, 2 and 4 vCPUs. |
| DISPLAY-IPC-TIMEOUT | FAIL | Historical terminal output and desktop reactivation failures remain unresolved. The first 4-vCPU cold keyboard run failed F2 reactivation after rebind. The retry passed. |
| PHYSICAL-QUALIFICATION | PARTIAL | Historical QEMU no-COM1 diagnostic retrieval passed. T440p cold and runtime mouse attach and Synaptics physical click remain unresolved. ProDesk USB keyboard login is NOT_RUN. |

## Preserved baseline

The HW-USB-04 USB ownership audit passed and its authority contract and Ring 3 event decoder remain in place. The existing kernel Mass Storage driver remains the incumbent. Ordinary desktop boot and shutdown passed at 1, 2 and 4 vCPUs. Native mouse motion, buttons and hotplug passed. Native USB keyboard tests passed across the initial matrix and isolated retry, with the original 4-vCPU reactivation failure still open. No scheduler, PTY, VFS or compositor behavior was changed. [HW-USB-04 baseline and logs](hw-usb-04-qualification.md)

The historical three-device Q35 run used a single xHCI function at `00:04.0`, BAR `0xfebd4000`, `qemu-xhci,id=usb,p2=3,p3=0`, ports 1 mouse, 2 keyboard and 3 read-only storage. At 1, 2 and 4 vCPUs the kernel rejected the multi-device probe, halted the controller and released its BAR reservation. Ring 3 acquired the legacy BAR mapping and bound both HID devices. Storage was unregistered in all three runs. Fixture SHA-256 before and after was `716ae5454cec63624acb8959fd48f497a4fd66524e3d69b707f5d8c74ceabd67`. This was a rejected-probe transition with retained DMA. [Baseline topology and hashes](../../target/hw-usb-04/exclusion-verified/)

## Fresh host checks

- Default offline kernel build and no-default-features check passed.
- Hosted sunlight-block passed 70 tests. Hosted sunlight-usb-mouse passed 14 tests.
- Hosted sunlight-vfs-server passed 99 tests and failed one. `runtime::tests::file_channel::boot_root_seed_precedes_registration_and_writable_service_publication` unwrapped `None` at `runtime/tests/file_channel.rs:108`. An isolated retry reproduced the failure. No VFS source was changed.
- Four focused host register checks passed using the production reset and polling code against simulated register memory. They cover accessible halt, inaccessible status, repeated inaccessible reset without command writes, and timeout. They do not model hardware DMA. [Harness and results](../../target/hw-usb-05/reset-checks.log)
- Both VFS ownership audits and `git diff --check` passed.

HW-USB-05 changes are limited to the two milestone reports and `kernel/src/usb_xhci.rs`. Existing HW-USB-04 source, reports and diagnostic images remain in the workspace.

## Fresh QEMU runs

- **PASS**, six Q35 cases. The ordinary ISO booted diskless with PS/2 input at 1, 2 and 4 vCPUs. The same ISO also booted with one disposable USB2 mass storage disk on `qemu-xhci,id=storage,p2=1,p3=0` at `00:04.0`, BAR `0xfebd4000`, root port 1, slot 1, interface 0, LUN 0, bulk IN `0x81` and OUT `0x02`. The kernel registered parent 1 with 131072 512-byte blocks. Authenticated VFS mounted `/mnt` as runtime attachment 1 with lease 1. Shutdown observed zero descriptions, references and pending block requests, synchronized and released lease 1, and entered ACPI S5. Each controller retained 20,480 DMA bytes. The incumbent remained the only controller owner. Fixture source and all three post-run copies matched SHA-256 `ef163b1b5f9cd657acbb9f523a08ac4334e39eca5167a25caab85990cb6ad0cf`. ISO SHA-256 was `07ad3ee9f152f646ecbf9f4c154127dfc0790988a0596fb9e850af8c73cd6a17`. [Matrix log](../../target/hw-usb-05/native.log)
- **BLOCKED**, fresh three-device coexistence at 1, 2 and 4 vCPUs. Q35 with i8042 disabled used one xHCI function at `00:04.0`, BAR `0xfebd4000`, mouse on port 1, keyboard on port 2 and disposable read-only Mass Storage on port 3. The first collection failed its assertion for capture-only halt and grant messages. The retry checked the kernel's rejected-probe marker, actual PCI and USB topology, both Ring 3 HID bindings and absence of block registration. The legacy BAR was available to HID after probe rejection. Detailed transition messages are preserved from HW-USB-04. The fresh fixture SHA-256 matched before and after at `8012fbbfe4bc9de9ad0b81ad62a1ad41c847246c0a05d62b490f0c98d52459e1`. [First collection](../../target/hw-usb-05/exclusion.log) · [Retry matrix](../../target/hw-usb-05/exclusion-retry.log) · [Fixture hashes](../../target/hw-usb-05/exclusion-retry/media-hashes.json)

Fresh protected FAT boot, native HID input and hotplug traffic, planned controller handoff, injected DMA or owner faults, active storage removal, and the 100-transaction mixed stress matrix are **NOT_RUN**. The protected and legacy ownership paths still require independent withdrawal proof. No userspace storage device was published and no host or production disk was used.
