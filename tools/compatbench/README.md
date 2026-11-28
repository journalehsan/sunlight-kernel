# compatbench

Measure one static Linux/musl executable under Helios in Sunlight and under
Alpine Linux in a matched QEMU VM. Alpine is the baseline. A score of 100
means parity and higher is better. The results describe observed application
performance in these guests, including their kernels, schedulers,
filesystems, and clocks.

## Build and run

Run from the repository root. The checked-in runner targets the x86-64 BIOS
launch in `tools/test.sh`. The ISO helper uses the normal Sunlight build
artifacts and Limine tooling. If you have a clean checkout, run the
repository's standard build first to populate the embedded services
(`./tools/build.sh`, then exit its VM). The benchmark ISO adds the stamped
ELF at `/bin/compatbench` and enables the disposable `SUNSTATE` test disk
used by Sunlight's boot gates. It uses the standard local root TTY login.
The host needs QEMU, Python 3.11+, curl, binutils, xorriso, dosfstools, and
mtools. Install the `x86_64-unknown-linux-musl` Rust target if
it is absent.

```sh
rustup target add x86_64-unknown-linux-musl
RUSTFLAGS='-C relocation-model=static -C target-feature=+crt-static -C link-arg=-no-pie' \
  cargo build --locked --release --target x86_64-unknown-linux-musl \
  --manifest-path tools/compatbench/Cargo.toml --target-dir target/compatbench-build
mkdir -p target/compatbench-bin
ELF=target/compatbench-bin/compatbench
cp target/compatbench-build/x86_64-unknown-linux-musl/release/compatbench "$ELF"
bash tools/stamp_helios_elf.sh "$ELF"
readelf -hlWd "$ELF"
sha256sum "$ELF"

bash tools/compatbench/sunlight-iso.sh "$ELF" target/compatbench-bin/sunlight.iso
python3 tools/compatbench/run.py "$ELF" target/compatbench-bin/sunlight.iso target/compatbench-results
python3 tools/compatbench/compare.py \
  --alpine target/compatbench-results/r{1,2}-alpine/report.json \
  --helios target/compatbench-results/r{1,2}-helios/report.json

python3 -m unittest discover -s tools/compatbench -v
```

The stamp is applied once before deployment. The runner verifies the x86-64
ELF has no interpreter or shared-library dependencies, then verifies a readback
from each guest disk against the host SHA-256. Each guest also hashes the
executable it actually runs, including Sunlight's initramfs copy. Compare rejects reports with
different hashes or run settings.

The runner downloads Alpine Virtual 3.24.4 from the official release directory
and checks it against the published SHA-256, pinned in `run.py`. To fetch and
verify the image independently with the upstream checksum:

```sh
mkdir -p target/compatbench-alpine
(
  cd target/compatbench-alpine
  base=https://dl-cdn.alpinelinux.org/alpine/v3.24/releases/x86_64
  iso=alpine-virt-3.24.4-x86_64.iso
  curl -fLO "$base/$iso.sha256"
  curl -fLO "$base/$iso"
  sha256sum -c "$iso.sha256"
)
```

Each guest directory contains the exact QEMU command in `launch.sh`, the
guest command, deployed hash, and logs. To replay a launch command manually,
create the socket's parent directory and attach the serial or QMP client as
appropriate. Alpine uses the verified ISO's kernel and initramfs with a serial
console argument. Sunlight boots its ISO through Limine and receives the
benchmark command through its hardware TTY. The host makes a fresh copy of
one virtio FAT32 disk per guest, and the benchmark opens the same fixture
contents in each. Alpine mounts it as vfat at `/mnt/bench`, and Sunlight uses
its FAT32 driver at `/state`. The fixture is under `users/0` on both. The benchmark needs no shell, network, `/proc`,
perf, or hyperfine inside either guest.

The defaults follow `tools/test.sh` with the i440fx `pc` machine, qemu64 CPU,
two vCPUs, 1024 MiB of RAM, and default QEMU timing. The runner selects KVM
when `/dev/kvm` is accessible and TCG otherwise. Both launches always use the
same QEMU executable and settings. Use `--machine` to pin a concrete machine
version and `--accel`, `--cpu`, `--cpus`, and `--memory` to reproduce a
specific supported launch. Keep unrelated VMs stopped during measurements.
The runner waits for each VM to terminate before starting the next and
reverses their order each round. `environment.json` records the QEMU
version, guest settings and image digests.

## Measurements and scoring

`--warmups`, `--samples`, `--rounds`, and `--ops CPU SYSCALL FILESYSTEM IPC`
apply to both guests. Each timed operation is one recurrence step, one
direct `libc::syscall(SYS_getpid)`, one `openat` and `close` pair, or one
one-byte echo round trip over two pipes. A separately calculated checksum is
checked after each CPU batch. IPC creates the child and performs an initial
echo before timing, then closes the pipes and reaps the child afterward.
All times come from `CLOCK_MONOTONIC` around batches. A sample must span at
least 1 ms and 100 times the smallest positive clock step probed in that
guest. Increase the relevant batch size for both guests if either reports
short batches. Failed and unsupported workloads carry their error and any
samples collected before failure.

The host timeout covers the entire VM run, including boot and IPC. The
benchmark publishes a checkpoint before starting IPC and replaces it with
the final report after cleanup. If IPC stalls and the checkpoint is recoverable, it keeps the
earlier results and marks IPC incomplete. Each report keeps raw batch
durations in ns and the operation count, median, and IQR in ns/op. The
comparison pools per-guest samples from the supplied rounds and computes
median and IQR using linearly interpolated quantiles. Supply paired reports
in a common configuration. You can pass only one guest's reports to show
available timings if its counterpart is unavailable.

Each score is `100 × Alpine median / Helios median`. The overall score is the
equal-weight geometric mean of syscall, filesystem, and IPC scores. CPU is
shown separately. The overall score is N/A if any of the three scores is
unavailable.
