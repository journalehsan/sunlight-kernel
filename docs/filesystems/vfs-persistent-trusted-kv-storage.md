# VFS-C2K2B: persistent trusted KV storage

**PARTIAL.** The copied VFS protocol and Ring 3 file dispatcher can sync an
authenticated writable description through its owning backend. The kernel
does not yet originate this operation, and the KV daemon still uses its
existing storage paths.

The approved destination is `/state/sunlight-kv`, with separate `kv.store`
and `broker.store` logs. Activation still requires trusted publication,
FAT-independent private access enforcement, embedded daemon attestation, and
an authorized import that preserves any existing logs. No log was moved or
overwritten by this change.

The four focused host library suites passed 430 tests. Both ownership guards
failed before and after with identical output. The broader hosted invocation
failed to build the no-std VFS service binary as a host test. Release builds,
parallel descriptor qualification, native restart, and closed-image checks
were not run for this stage. See the [results](vfs-persistent-trusted-kv-storage-results.json)
and the preserved [C2K2A evidence](vfs-trusted-kv-consumer-migration-results.json).
