# VFS-C2K8C3: page-backed tmpfs metadata

**PARTIAL.** All four matched 1-vCPU growth workloads passed on a verified
release image, including both orders with 32 MiB live. The complete resource
census and native retirement qualification remain open.

The VFS service now owns a linked index of 4 KiB segments allocated from its
existing frame provider. Each segment fits 255 data frame handles and a link
to the preceding segment. The inode holds a 24-byte index head and length on
x86_64; there are zero directory heap allocations. A 16 MiB file takes 4096
data slots and 17 metadata slots. Two take 8192 data slots and 34 metadata
slots. These are exact workload deltas derived from the index layout, excluding
baseline files, chunk slack, and allocator overhead.

The existing data quota still counts allocated data pages, including backing
for zero-filled holes. Metadata is counted separately per mount. The pool
allocates both types of slot independently of the index. Shrink and drop
release empty index segments, and failure releases every slot obtained by
the failed growth while preserving the old extent and contents. The fixed
VFS heap, region ledger, pool chunk size and executable limits are unchanged.

## Build provenance

The ordinary source build embeds the VFS ELF from its own OUT_DIR. Candidate
and other internally built VFS variants share the explicit invalidation
inputs. The outer build tracks the local dependency closure verified with
`cargo tree --offline -p sunlight-vfs-server`, Cargo configuration and the
linker script. The child Cargo invocation still determines what recompiles.
The linker script hash changes the child fingerprint when the script changes.
Externally supplied service variants retain their artifact interfaces.

The other ordinary embedded service entries in the shared release directory
still accept an existing ELF based on load address and format. This is a
source-audited stale-artifact risk for direct kernel-only builds; there is no
runtime reproduction for an individual non-VFS service in this stage.
`tools/build.sh` calls Cargo for these services before building the kernel.

From HEAD `3892c49d367ba02cb58b78de71851079c7e78f6a` with the local worktree,
the release command was:

```sh
SUNLIGHT_TRUST_LEGACY_STATE=1 SOURCE_DATE_EPOCH=1795996800 \
  cargo build --offline --release -p sunlight-kernel --features native_document_viewer -vv
```

The toolchain was rustc 1.98.0-nightly (8954863c8, 2026-06-05). A temporary
source-only change from 255 to 254 entries per segment caused the outer
kernel build to become dirty and recompile the VFS service. The kernel and
service hashes changed, and both kernels contain their corresponding
complete service ELF at file offset 36556448. The temporary change was
reverted. Logs, exact hashes, and guest outputs are under
`target/vfs-c2k8c3/`; the ledger records the acceptance artifact pair.
Historical `clean.elf` and `clean2.elf` from C2K8C2 remain invalid and
untouched. Restoring the source restored the exact VFS ELF hash; the
restored kernel ELF has a different whole-file hash and was not used for
the guest evidence.

## Qualification

| Case | Order | Verified live payload | Growth result |
| --- | --- | ---: | --- |
| A | Native | 16 MiB | PASS |
| B | Helios | 16 MiB | PASS |
| C | Native then Helios | 32 MiB | PASS |
| D | Helios then Native | 32 MiB | PASS |

Each isolated guest verified exact syscall counts and contents at 256, 512,
1024, 2048 and 4096 pages per file, then closed each descriptor without
removing the file until all growth finished. The runner removed the files,
verified orderly ACPI S5 with zero unresolved storage obligations and zero
pre-S5 descriptions and references, and independently checked both closed
FAT images. Each guest retained 40960 bytes of device DMA and reclaimed zero
device DMA bytes; this is separate from tmpfs page reclamation.

The pool mapping trace records 33 successful 512 KiB mappings in each
single-file guest and 65 in each combined guest. These are cumulative
events, not a pool occupancy census or a region count. Hosted tests directly
verify exact data quota, metadata count and provider frames through growth,
failure, truncation, repeated inode lifetimes and parallel growth. Guest heap
fragmentation, pool occupancy, physical frames, virtual regions and IPC
requests were not measured at every required phase. There was no separate
guest truncation checkpoint; neither unlink nor S5 proves full slot reclamation.

The complete 1-vCPU gate is therefore **PARTIAL**. The dependent 2/4-vCPU
gate is **BLOCKED**. Native concurrent growth, native pool fault injection,
authenticated acquisition with live large files, and VFS service retirement
with live slots remain **NOT_RUN**. FAT OPEN latency remains deferred.
Dual protected storage remains **BLOCKED** on boot-media provenance.

The separate supported-state regression passed authenticated login,
persistent KV, the shared Native and Helios namespace, actual Btop
execution, and independent closed FAT verification on the same release.
Both unchanged ownership guards passed before and after, with zero strict
findings and zero additions. Hosted runs passed 132 filesystem, 99 service,
122 registration, 226 kernel-library, 21 parallel descriptor and 11
focused parallel allocator tests. The broader libc run was stopped after
two secret-store tests stalled; that run is **PARTIAL**.
Ordinary, isolated I/O, and service-loss release builds and the
no-default-features check passed.
