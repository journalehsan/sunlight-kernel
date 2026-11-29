# VFS-C2K3A: shared Native and Helios namespace

**PASS** in the isolated coordinated candidate, with separate VirtIO and USB
secondary storage runs. Native and Helios independently observed and changed
the same ordinary Ring 3 VFS state. Production cutover remains **BLOCKED**.

Init launches a Native process that creates `/root/Downloads/c2k3a` and
writes `native` to `original`. Init enters the directory and spawns a
separate Helios process with that cwd. Helios opens the absolute directory,
checks `original` through an ordinary relative open, writes `helios` using
the directory FD, and creates `second` with the bytes `second`. Over a pipe it
signals init and waits while a second invocation of the Native ELF verifies
both relative files and renames the directory to `c2k3a-renamed`. Helios then
reads through the same directory FD, through its inherited cwd, and through
the new absolute path. Pipes carry only synchronization bytes.

The existing ABI scopes retained directory FDs to Downloads. The workload
uses that supported scope in the same service namespace and adds no routing
selection by executable or argv. The guest logs three Native and seven
Helios service descriptions at epoch 1, including the retained directory FD.
All three process invocations close their FDs and exit with status zero.
The service acknowledges metadata retirement before file owner retirement
for each exact process image. This also covers terminal closes that race
with exit and do not log a standalone CLOSE acknowledgement. Init releases
its cwd in the renamed directory; the descriptor census and the shutdown
census both report zero descriptions and references before S5.

The two independent static ELF images are built from the qualification
source in `tools/tests/vfs-shared-namespace.c`. The guest reads the seeds
`/boot/NATIVE.ELF` and `/boot/HELIOS.ELF` from the disposable protected FAT
device. Init creates executable destinations and the immutable embedded
`/bin/cp` copies the seeds using ordinary descriptors. The workloads execute
from the mutable files `/root/Downloads/c2k3a-native` and
`/root/Downloads/c2k3a-linux`: ordinary spawn uses authenticated copied OPEN
and positional acquisition, with an acknowledged source close for each
launch and Linux ELF detection for the Helios image. The existing loader,
1 MiB source cap and immutable bootstrap provenance are unchanged. No
runtime correction was needed; remaining executable acquisition outside
the existing service scope is unqualified.

The [results ledger](vfs-native-helios-shared-namespace-results.json) records
image hashes, regression checks and earlier failures. The original Native
applet qualification remains in the C2K3 ledger. Helios file sync and
production activation were not attempted.

```sh
SUNLIGHT_VFS_SHARED_NAMESPACE_TEST=1 SUNLIGHT_VFS_C2B_PCI=00:0b.0 \
  cargo build --offline -p sunlight-kernel --release --features vfs_c2j3a_native_io_test
python3 tools/test_vfs_protected_boot_io.py \
  target/x86_64-unknown-none/release/sunlight-kernel target/vfs-c2k3a-repro \
  --shared-namespace --busy
```
