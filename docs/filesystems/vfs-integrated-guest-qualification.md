# VFS-C2K7A ordinary integrated guest qualification

**PARTIAL.** The corrected 1-vCPU fixture reaches authenticated VFS
registration, root readiness, fstab completion, base service startup, and
persistent KV registration. The authenticated user session and orderly
shutdown did not complete. The mandatory integrated gate remains open.

The [runner](../../tools/test_vfs_integrated_guest.py) uses the ordinary
default kernel features and the two-boot KV fixture's explicit
`SUNLIGHT_TRUST_LEGACY_STATE=1` provisioning. Put disposable FAT32
`SUNSTATE` on the first VirtIO slot; a label on the second disk does not
authorize state. Limine supplies immutable boot resources. The auxiliary
FAT volume publishes at `/mnt`; fstab completes before base service startup.

```sh
env -u SUNLIGHT_INJECT_PHASE SUNLIGHT_TRUST_LEGACY_STATE=1 \
  cargo build --offline --release -p sunlight-kernel
python3 tools/test_vfs_integrated_guest.py \
  target/x86_64-unknown-none/release/sunlight-kernel target/vfs-c2k7a/retry
```

The boot-first attempt preserves the original symptom, `persistent startup
failed: Access`. With state first, the ordinary daemon registers and enters
its IPC loop. The QMP login capture shows the selected root account, four
masked characters, and then “Invalid username or password.” The synthetic
password matches the embedded shadow hash when verified independently. This
isolates the observed failure to the guest login path after input delivery;
the failing step within authentication or session grant delivery is unknown.
No shell commands ran.

In a separate 1-vCPU smoke, the existing login screen power action entered
VFS settlement. The only inventory is **before** settlement: zero description
rows and references, two committed attachments and two active leases. Each
parent showed zero pending blocks, requests, flushes, and mapping users, with
20,480 bytes of device DMA retained and zero reclaimed. The guest did not
emit a pre-S5 inventory or settlement confirmation before the runner deadline.
Final counts and orderly closed-image verification remain unobserved.

See the [results ledger](vfs-integrated-guest-qualification-results.json).
Raw evidence is under `target/vfs-c2k7a`; the historical C2K7 report and
ledger are unchanged. Diagnose authentication and settlement independently,
then finish the existing integrated workload on one vCPU before repeating on
two or four. Track tmpfs, the three-layout partition port, the hosted libc
secret-store timeout, the Native C/C++ matrix, and other isolated gates in
the [prior ledger](vfs-final-production-qualification-results.json).
