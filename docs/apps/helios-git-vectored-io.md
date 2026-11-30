# HELIOS-GIT-04: service writev and local Git

**PASS for the requested local Git workflow.** On a fresh tmpfs, the ordinary
authenticated Helios shell ran the unchanged Git 2.56.1 executable. Native
SHA-256 returned `1df52e733ac5a90d5040f053644c94a5b0d45991455c7368460aabf4a6e9bf6d`.
Acquisition and loader capacity were both 4,429,976 bytes.

| Operation | Exit | Observation |
| --- | ---: | --- |
| Git init, then porcelain status | 0, 0 | Native cat read `ref: refs/heads/master` from HEAD; porcelain was empty. |
| Independent directory inspection | 0 | Config, HEAD, refs/{heads,tags}, objects/{pack,info} present. Native stat could not find HEAD.lock or config.lock. |
| Configure author; copy fixture; git add sample | all 0 | Native cat confirmed Tester, tester@localhost and the deterministic working-tree line. |
| Staged porcelain and cached diff | 0, 0 | `A  sample`; new file 100644, blob abbreviation 2b6ab1f, added line `SunlightOS Git permission fixture`. Native stat found a 104-byte index and no index.lock; objects/2b appeared. |

The [machine-readable results](helios-git-vectored-io-results.json) distinguish
the ordinary TTY previews from complete foreground bytes and ordered
syscall:errno pairs captured in a separate diagnostic replay. ANSI colors and
whitespace are preserved there. Init warned about missing templates. Probes
including symlink (ENOSYS) and readlink (EIO) remained nonfatal; there was no
remaining failure blocking the requested commands. Network Git and commits
were **NOT_RUN**.

## Why both calls failed

The [previous trace](helios-git-permissions-init.md) had Linux writev (20),
fd 3, returning EIO. Replaying the old path showed the first nonempty iovec
was 23 bytes. The descriptor was service-backed and writable; scalar write
admitted the authenticated WRITE and parked. Its pending return was **43**,
the synthetic frame's syscall number. The scalar continuation rewound the
synthetic frame's return address, but the outer Linux frame was never rewound.
Native-result translation passed 43 through. The vector shim compared 43
against 23 and synthesized Linux EIO. It neither obtained a VFS error reply
nor consumed the write completion.

A separate diagnostic of cleanup saw Linux unlink (87) enter ordinary
namespace mutation. At admission the copied-file channel reported
`Busy requested=20 outstanding=2 replied=false`: these are **wire** opcodes
UNLINK and WRITE. The one-publication-per-caller check rejected the mutation;
the syscall adapter mapped Busy to EIO. Native stat still saw the empty
0666 lock. No pathname policy rejection or backend unlink occurred. Fixing
the source of the stranded publication sufficed; unlink code did not change.

## Operation and evidence boundaries

Helios validates at most 1,024 vector descriptors, checked total length and
address ranges, and gathers one ordered prefix into the existing 4,096-byte
WRITE capacity. Empty vectors contribute nothing. Larger calls can return a
short count; callers retry the remainder. One service operation covers all
bytes reported, so independent vectors cannot interleave and append uses the
live EOF under the existing VFS serialization. Ring 3 owns data, offsets,
permissions and description lifetime. No VFS heap or page-pool changes were
needed.

The real syscall frame parks and resumes. The publication remembers the
original descriptor number alongside the existing caller identity, token and
registration epoch. Resume consumes that operation without reopening the fd,
recopying vectors or submitting another write. Service short counts and errno
are delivered directly. **PARTIAL for readv:** source review found the same
temporary scalar-frame mechanism; service readv was neither changed nor
runtime-qualified by this milestone.

Hosted tests cover bounded gather and overflow, short and error replies
consumed once, duplicated descriptions, append serialization, and page
allocation rollback. In the ordinary guest a Linux ABI probe checked ordered
bytes across a page boundary, zero vectors, a 4,096-byte short write, dup and
append offsets, EBADF, EFAULT and tmpfs allocation quota failure (ENOSPC).
The failed allocation left size and cursor unchanged. Closed-file unlink and
unlink with a retained reader both succeeded; the reader could still read the
original data after the pathname disappeared. The persistent FAT fixture
exercised writes, aliasing, append and readback; independent mtype verified
all 4,097 bytes after shutdown. Retained-open FAT unlink and guest physical
allocator fault injection are **NOT_RUN**; the tmpfs result does not imply a
FAT unlink contract.

Both unchanged ownership guards passed before and after implementation. The
ordinary, native-I/O-test and service-loss-test release builds passed, as did
the no-default-features check, focused host suites, 123 registration/lifecycle
tests and all 21 descriptor tests in parallel. The ordinary guest passed
chmod, authenticated login, persistent KV, shared namespace and Btop.
Pre-S5 inventory was zero descriptions and references, with neither parent
holding unresolved work. Each retained 20,480 DMA bytes; neither reclaimed
DMA. Offline fsck returned zero on both closed images; the state volume
reported an uninitialized free-cluster summary. KV, broker and shared
payloads were checked independently.

Reproduce with the HELIOS-GIT-03 ordinary build and
`python3 tools/test_helios_git_vectored.py KERNEL FRESH_OUTPUT NATIVE_HASH`.
Evidence is under `target/helios-git-04/`: `before2` records the pending
return, `unlink-qualified` the Busy conflict, `final` the ordinary guest and
closed disks, and `capture` the separate syscall and full-output trace.
Two earlier diagnostic boots **FAIL** before login with “write did not
settle; DMA remains pinned”; another diagnostic was **BLOCKED** at the shell
observation. Later successful runs do not explain those startup failures.
