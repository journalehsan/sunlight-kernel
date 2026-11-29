# VFS-C2K2B1: service-owned file synchronization

Native acceptance is **PASS**. The milestone is **PARTIAL** because both
unchanged ownership guards still fail with the same findings as C2K2B.
The ordinary guarded boot remains **BLOCKED**.

Native `sunlight_libc::file_sync` (syscall 153) checks the descriptor's
write capability and submits the existing `SYNC` request with its opaque
token, caller identity and registration epoch. The copied file continuation
parks the caller and validates the reply before returning; it holds no
kernel VFS lock across the wait. The service owns the open description and
handles sync and final close through the existing ordered file queue.
Kernel-owned descriptions retain their existing path. The native ABI,
production defaults and kernel stack settings are unchanged.

The authenticated service resolves the token and checks write access again.
On the persistent FAT route it runs the backend sync and waits for the
leased block flush. The VirtIO barrier checks the typed completion and
settles the lease's flush ticket before returning. A filesystem error in
the service reply is mapped to the native errno. Transport or validation
failure returns I/O error.

Helios does not translate Linux `fsync` (74) or `fdatasync` (75);
both fall through to ENOSYS. Helios synchronization is **NOT_RUN** because
the existing ABI does not support it.

The C2K2B host failure is preserved in `target/vfs-c2k2b/host.log`. The
host test harness links `std` and reports E0152 because the native
`no_std` service binary defines its own panic handler. The supported host
invocation selects libraries with `--lib`. The protected candidate builds
the service binary for `x86_64-unknown-none` and embeds it in the guest.

The [results index](vfs-service-owned-file-sync-results.json) records the
guest, build and regression outcomes. The disposable image runner is
`tools/test_vfs_protected_boot_io.py`. It checks that an authenticated
sync reply precedes the ordinary application's success marker, then checks
close acknowledgements, guest poweroff, exact image contents and
`fsck.fat -n` on both closed images.

Reproduce with the existing Limine ISO and a fresh evidence directory:

```sh
SUNLIGHT_VFS_C2B_PCI=00:0b.0 cargo build --offline -p sunlight-kernel \
  --release --features vfs_c2j3a_native_io_test
python3 tools/test_vfs_protected_boot_io.py \
  target/x86_64-unknown-none/release/sunlight-kernel \
  target/vfs-c2k2b1/reproduction --busy
```

The native `cat` fixture overwrote `/mnt/OTHER.TXT` with the exact 16-byte
payload `nonboot-payload\n`. Request 62, epoch 1, returned errno 0 before
the syscall returned success. The close was acknowledged before the
consumer census, and pre-S5 settlement reported zero descriptions and
references. The nonboot image changed only at the payload bytes, and the
boot image was byte-identical. Both closed images passed FAT integrity.
