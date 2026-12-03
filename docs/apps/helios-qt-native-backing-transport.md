# HELIOS-QT-27: Native backing transport

The ordinary authenticated release guest acquired an independent hold on the sealed 18,664-byte generation and acknowledged its release on 1, 2 and 4 vCPUs. QT-26's ownership mechanism and its 32-record limit are unchanged. The guest workload and observation points are opt-in. No physical frames were acquired or mapped.

| Guest | Native evidence |
|---|---|
| Normal, 1/2/4 vCPUs | VFS acquired and released request 53 under epoch 1, endpoint 1, service identity (PID 3, incarnation 50, image 25), caller (1, 49, 24). Object 624 and all five distinct service virtual page addresses matched across source descriptor closure, replacement, and retirement. |
| Caller exit, 1 vCPU | VFS retained the range and paused before sending the acquire reply. Init killed and reaped child (6, 53, 30), then resumed VFS. The same registration accepted late acquire and release for request 54. The child did not consume the reply or request release. |
| Fault boundaries, 1 vCPU | Request 53 was cancelled under the publication lock before dispatch. Request 54 succeeded. The first release delivery failed at the copy boundary; retry reached VFS once. For both operations, VFS submitted a mismatched registration before the valid reply and a duplicate afterwards. Only the valid replies were accepted. |
| Capacity, 1 vCPU | Four real releases dropped provider holds while their authenticated acknowledgements were withheld. With 28 more holds active, request 33 was refused before dispatch. A file stat triggered delivery of the four original acknowledgements; request 86 acquired the freed capacity. All 34 acquisitions in the complete workload settled. |

Every successful workload returned to the tmpfs baseline of **622 inodes, 3 data pages and 3 index pages**. Acquisition and release borrowed the five original provider slots; the addresses identify service virtual pages only. The matching release acknowledgements account for every acquired obligation. The existing shutdown gate requires an empty file publication pool except for shutdown itself. The final inventory showed zero service descriptions and references, leases 1 and 2 released, both parents vacant with no unresolved transport, an ACPI S5 write and QEMU exit 0.

In a separate withdrawal guest, VFS destroyed its own registered endpoint while the release was outstanding. The kernel reported one obligation after registration retirement; VFS still held the inode. Shutdown returned an error with zero descriptions and references and never wrote S5. The host then stopped QEMU. An earlier fixture passed the endpoint number instead of the service-owned capability; that failed run is preserved and excluded from the result.

The first capacity probe also established a separate provider limit: with all source handles still open, request 82 returned errno 24 after 29 successful holds. It never reached 32 transport records. The delayed-ack workload qualifies the transport boundary without increasing either limit.

Build using `SUNLIGHT_QT27=1 cargo build --offline --release -p sunlight-kernel` with ordinary default features. Leave `SUNLIGHT_QT27_CASE` unset for normal, or select `child`, `faults`, `capacity` or `withdraw`. Replace only `/boot/sunlight-kernel.elf` on a copy of the QT-20 phase-a boot disk. Use the QT-12 replay state disk and QT-16 auxiliary disk in snapshot mode under KVM with 4096 MiB. The driver settings match the earlier publication guest. Serial logs and individual boot images are under `target/helios-qt-27`; use `python3 tools/helios-dynamic-elf/check_backing_guest.py LOG CASE` to check serial evidence. Process exit status was observed separately.

Host verification: 130 production registration/adapter tests and 11 file codec tests passed. Both unchanged ownership guards reported zero findings. See the [machine-readable ledger](helios-qt-native-backing-transport-results.json) for individual runs and serial digests.
