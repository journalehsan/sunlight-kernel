# VFS-C2K6C2: native C and C++ regression closure

**PASS:** All 94 cases passed at each of 1, 2 and 4 vCPUs, with zero
descriptor rows and references after every case.
The [results ledger](vfs-native-c-cpp-regression-closure-results.json) records
the independent qualification gates. Normal guarded boot remains **BLOCKED**:
the unchanged strict ownership guard still finds 16 Ring 0 references.
The unchanged no-growth guard reports zero additions.

## Append

The historical `stdio-full` child exited 30 at its append `fopen`. The
native service OPEN allowlist excluded `O_APPEND`, and a second check
rejected the parsed flag. OPEN now accepts regular-file append and retains
the flag in the existing shared descriptor status, so `F_GETFL`, `F_SETFL`,
duplication and inheritance use the same status as the other descriptor
operations. This also supports libc's append `fdopen`, which uses
`F_SETFL`.

The kernel snapshots status and token together and carries append as one
option on the existing authenticated WRITE request. The service first checks
the caller, token and write access. It selects live EOF and writes through
the retained handle under the same filesystem lock, which also serializes
independent descriptions. FAT refreshes the handle's size from the directory
entry. A successful partial write advances the shared cursor by the reported
count from the selected offset. Empty or failed writes leave the offset
unchanged, and the existing sync path still controls persistence.

The tmpfs copied-transport test interleaves two independent writers to an
existing file, checks a duplicate's cursor, seeks away from EOF, and checks
exact bytes. The FAT attachment test interleaves two independent writers,
checks read-only denial and cursor updates, then syncs, withdraws, reattaches
the same media and verifies the original prefix and appended bytes.

## C++ output diagnosis

The preserved `target/vfs-c2k6c1/capture-2-final` capture identifies
`cpp-runtime` as case 22 and `cpp-runtime-native` as case 27. Both child
exit statuses were 0. Both captured exactly `exception OK\n` on stdout and
zero bytes on stderr. For each case the expected stderr is empty and the
expected stdout is exactly:

```text
exception OK
TLS OK
static initialization OK
atexit OK
```

The first missing operation in each case is the worker's insertion of its
thread-local string, `std::cout << local` in
[`cpp-runtime.cpp`](../audit/probes/cpp-runtime.cpp). The preserved serial
logs show that the worker launched and exited normally. Both variants compile
the same probe against the same native runtime.

The C pthread adapter uses the native descriptor snapshot syscall. That
snapshot copied the opaque service-backed stdout entry, but the snapshot
thread skipped the private VFS publication path and had no Ring 3 alias for
its exact caller identity. Looking up the entry in the kernel was insufficient
to use it in the service. The first worker write fails; `ostream::write`
sets the shared `cout` bad bit. The worker newline, subsequent main-thread
insertion and atexit insertion all observe that state and submit no bytes.
This ostream writes directly, retries positive short writes, and has no
buffer for flush or process exit to drain. The failure is independent of
append and does not require changing the C++ runtime or expected output.

Snapshot workers carrying service stdio now use the existing private worker
publication and authenticated stream derivation. The service installs an
alias to each retained description before publication. The kernel validates
the exact parent entries at derivation and revalidates the snapshot before
retaining its kernel references and enqueueing the worker. Abandonment and
exit use the existing retirement path. This change covers stdio on the
snapshot thread path; it does not qualify arbitrary non-stdio service FDs
in native snapshots.

The unchanged suite compares exact byte strings wherever it declares output
expectations, checks exit statuses and reap evidence, and archives raw bytes
for both streams in every case. Some cases have deliberately unspecified
streams, including diagnostics with runtime timings; those streams do not
have a golden byte string. See the results ledger for run directories and
settlement checks. Earlier failing captures remain at their original paths.
