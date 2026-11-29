# VFS-C2J3C1 unexpected retirement panic resolution

**PASS** for the mandatory acceptance: the previously failing native unexpected
VFS service-loss scenario now retires both committed physical parents without a
kernel panic and reaches `[BOOT-FAULT] zero unresolved ownership`. The wider
milestone is **PARTIAL** only because the two unchanged ring-0 ownership guards
still fail and guarded ordinary boot and the historical C2C checksum remain
blocked.

The original failed evidence is preserved at
`target/vfs-protected-boot-failure-closure/service-loss-run-3` and
`.../service-loss-run-4`. The baseline replay is in
`original-reproduction/serial.log` within the new evidence directory,
`target/vfs-unexpected-retirement-panic-resolution/`. Nothing was committed or
pushed.

## Root cause

The per-core static idle stacks were declared `[[u8; KERNEL_STACK_SIZE];
MAX_CORES]`, which has alignment 1, so `CORE_IDLE_STACKS[cpu]` and
`core_idle_stack_top(cpu)` could be an **odd** address. `build_kernel_idle_frame`
(`kernel/src/sched/mod.rs:4301`) builds an `iretq` frame such that
`core_idle_entry` runs with `rsp = stack_top - 8`. The x86-64 SysV ABI requires
`rsp % 16 == 8` at a function entry, i.e. `stack_top % 16 == 0`; an odd
`stack_top` violated that contract for every instruction executed on the idle
stack.

`settle_retired` (`kernel/src/vfs_n1j_test.rs:987`) runs on that idle stack via
`accounting::idle_loop` (`kernel/src/sched/accounting.rs:103,109`). It walks
`settle_parent` (`kernel/src/vfs_n1j_test.rs:1032`) and prints the C1E2
settlement line at `kernel/src/vfs_n1j_test.rs:1054`. On the misaligned stack the
print emitted the raw nightly `format_args!` template bytes
(`queue=\xc1 \x00\x80\x08 …`) and then several kilobytes of `.rodata` — a copy
that includes the literal text of the `panic`/`alloc_error` format strings. The
harness and serial trace therefore read a spurious `KERNEL PANIC / Out of
memory` fragment that was never an actual panic.

The mechanism is a precise interaction with the compressed `format_args!`
representation used by the pinned nightly:

- `core::fmt::Arguments` is `{ template: NonNull<u8>, args: NonNull<rt::Argument> }`.
- `Arguments::as_str` (toolchain `library/core/src/fmt/mod.rs`) returns
  `Some(str::from_raw_parts(template, args >> 1))` **iff** the low bit of `args`
  is set, and `None` otherwise. The placeholder representation relies on the
  `rt::Argument` array being naturally aligned so that low bit is 0.
- With an odd idle stack, the `rt::Argument` array materialised for the C1E2
  `serial_println!` landed at an odd address. `as_str()` returned `Some`, so
  `core::fmt::write`'s fast path called `writer.write_str(template[..args >> 1])`
  and dumped `.rodata` from the template pointer. Literal-only strings were
  unaffected because they take the static-string representation directly.

A raw port-I/O probe (bypassing `core::fmt`) measured the idle stack directly:
before the fix `rsp = 0xffffffff917f0261` (odd); the deepest observed use was
1848 bytes of the 32768-byte stack. The idle stack was **not** overflowing, and
the argument values (`queue = 0x10c2000`, `bounce = 0x10c6000`,
`retained_bytes = 20480`) were correct — only their formatting was corrupted.
This ruled out the earlier stack-overflow hypothesis, and the 32 KiB
`KERNEL_STACK_SIZE` is unchanged.

The historical corrections were reviewed and are not the cause: C1E6A was a
post-probe retirement alias, C1E6B was a large registration temporary (same
*class* — stack layout — but a different mechanism), and C2H was the descriptor
incarnation work, which is re-verified below.

## Correction

One coherent change in `kernel/src/sched/mod.rs`:

- `CORE_IDLE_STACKS` is now a `#[repr(align(16))] struct CoreIdleStacks` so
  `stack_top = base + KERNEL_STACK_SIZE` is 16-byte aligned.
- `core_idle_stack_top` (`kernel/src/sched/mod.rs:4351`) is the single authority
  for the idle stack top and now asserts `top % 16 == 0`.
- `init_core_idle_contexts` (`kernel/src/sched/mod.rs:4368`) and
  `Scheduler::pick_next` both call `core_idle_stack_top(cpu_id)` instead of
  recomputing the top inline, so the invariant cannot regress at one call site.

The fix preserves incarnation-aware descriptor retirement, exact reference
accounting, independent physical parent ownership, authenticated service epoch
validation, confirmed transport settlement, protected boot authorization, and
fail-closed pathname/descriptor behaviour. It does not suppress the panic,
weaken an ownership assertion, add unconditional cleanup, increase the stack
size, or add a retirement framework.

## Native acceptance

Build (`SUNLIGHT_VFS_C2B_PCI=00:0b.0`) and run:

```sh
SUNLIGHT_VFS_C2B_PCI=00:0b.0 \
  cargo build --package sunlight-kernel --release --features vfs_boot_service_loss_test
python3 tools/test_vfs_protected_boot_io.py \
  target/x86_64-unknown-none/release/sunlight-kernel \
  target/vfs-unexpected-retirement-panic-resolution/service-loss-run-1 --fault service-loss
```

Five fresh source-built guest runs in the single-vCPU, 2 GiB environment all
**PASS**. The kernel ELF is byte-identical across the runs
(`sha256 f2933a3d85ab23067e598c78c88ecdb1333c3a86deff753839e09b48fcf811b1`).

| Check | Run 1 | Run 2 | Run 3 | Run 4 | Run 5 |
| --- | --- | --- | --- | --- | --- |
| Unexpected retirement of authenticated VFS service | PASS | PASS | PASS | PASS | PASS |
| Stale READ rejected | PASS | PASS | PASS | PASS | PASS |
| New OPEN rejected | PASS | PASS | PASS | PASS | PASS |
| Ordinary admission closed | PASS | PASS | PASS | PASS | PASS |
| No persistent kernel FAT fallback | PASS | PASS | PASS | PASS | PASS |
| No kernel panic | PASS | PASS | PASS | PASS | PASS |
| Continued kernel progress | PASS | PASS | PASS | PASS | PASS |
| Both physical parents settle independently | PASS | PASS | PASS | PASS | PASS |
| `[BOOT-FAULT] zero unresolved ownership` | PASS | PASS | PASS | PASS | PASS |
| No `[ACPI] Shutdown:` | PASS | PASS | PASS | PASS | PASS |

Each run committed protected `/boot` (parent 1) and writable `/mnt` (parent 2)
on separate VirtIO parents, retired the service with SIGKILL, saw both stale
reads and both new opens rejected (`[BOOT-LOSS] stale read and new open
rejected` ×2), closed both service-owned descriptions, and retired both parents:

```
[VFS-C1E2] exact service image retired lease=vacant pending=0 mapping_users=0 queue=0x10c2000 bounce=0x10c6000 retained_bytes=20480
[VFS-C1E2] exact service image retired lease=vacant pending=0 mapping_users=0 queue=0x10bd000 bounce=0x10c1000 retained_bytes=20480
```

Per-parent accounting at the fault fixture inventory (identical for parent 1 and
parent 2 in all five runs):

| Obligation | Parent 1 | Parent 2 |
| --- | ---: | ---: |
| Committed attachments | 0 | 0 |
| Active leases | 0 | 0 |
| Outstanding block requests | 0 | 0 |
| Mapping users | 0 | 0 |
| Pending required flushes | 0 | 0 |
| Service-owned retained data | 0 | 0 |
| Unresolved ownership | false | false |
| Retained transport buffers (bytes) | 20,480 | 20,480 |
| Reclaimed DMA (bytes) | 0 | 0 |

Settlement is exact: every lease, attachment, request, mapping user and flush is
released independently per parent. The 20 KiB per-parent transport allocation
(4 queue pages + 1 request page) is the pinned device DMA the isolated fixture
does not tear down; it is a device allocation, not an outstanding lease
obligation, and matches the orderly-shutdown fixture. It is **not** classified
as reclaimed.

Both closed images passed independent read-only `fsck.fat -n` and were
byte-identical before and after (exact payload verification); no write leaked
from the retired service.

The regression harness requires a vacant inventory for each parent, zero
service descriptions and references, and no panic marker. It accepted all
five recorded traces and rejected the baseline replay and traces with either
parent's inventory removed. A sixth guest boot using the saved corrected ELF
passed the tightened harness with fresh disk fixtures; see
`harness-verification-run/serial.log` and its two FAT verification logs.

## Regression protection

| Suite | Result | Evidence |
| --- | --- | --- |
| C2J3C protected publication failure (4 boundaries) | **PASS** | `publication-failure/serial.log` |
| C2J3B orderly shutdown, normal | **PASS** | `orderly-normal/serial.log` |
| C2J3B orderly shutdown, delayed acknowledgement | **PASS** | `orderly-delayed/serial.log` |
| Native and Helios protected boot I/O | **PASS** | `orderly-normal/serial.log` |
| Independent multi-parent storage ownership | **PASS** | service-loss + orderly runs |
| C2H descriptor incarnation corrections | **PASS** | `descriptor.log` (21 tests) |
| C1E6A / C1E6B retirement and stack corrections | **PASS** | `--c1e12` replay + descriptor suite |
| Filesystem / storage / IPC / VFS service host tests | **PASS** | `host.log` (487) |
| VirtIO host tests | **PASS** | `virtio.log` (33) |
| Registration host tests | **PASS** | `registration.log` (121) |
| Parallel descriptor tests (8 threads) | **PASS** | `descriptor.log` (21) |
| Production kernel release build | **PASS** | `release-production.log` |
| C2J3A candidate kernel release build | **PASS** | `release-candidate.log` |
| Candidate + compressed-resource release build | **PASS** | `release-compressed.log` |
| C1E10–C1E12 FAT publication / mutation / private mmap | **PASS** | 6 saved-image replays, `c1e10-*.log`…`c1e12-*.log` |

The C1E10–C1E12 regression is a **saved-image replay** of the previously
qualified `target/vfs-c2j3/c1e1{0,1,2}.elf` artifacts, distinct from the five
fresh source-built service-loss runs above. Host suites use `--lib`
(`sunlight-block`, `sunlight-fat`, `sunlight-fs`, `sunlight-ipc`,
`sunlight-vfs-service`) because the service `bin` test target duplicates the
`panic_impl` lang item under `std`.

## Ownership accounting

Both unchanged guards were run before and after the change and are identical
ignoring line numbers:

- Strict inventory (`--check`): **FAIL**, 71 ring-0 VFS ownership references.
- No-growth (`--no-growth`): **FAIL**, the same four historical findings
  (`storage::mount`, `linux_procfs::mountinfo_snapshot`, `sys_linux_statfs`,
  `process::mmap::sys_mmap`).

The `sched/mod.rs` edit adds no ownership reference; only line numbers shifted.
Guarded ordinary boot is **BLOCKED**. Historical C2C checksum verification is
**BLOCKED** without the original manifest.

## Explicitly not run

- Native busy-admission retry during shutdown: **NOT_RUN**.
- USB shutdown and reset: **NOT_RUN**.
- Post-insertion publication rejection acknowledgement: **NOT_RUN** (unchanged
  from C2J3C).
