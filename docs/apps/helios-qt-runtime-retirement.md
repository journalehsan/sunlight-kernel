# HELIOS-QT-16: authenticated runtime retirement

**PARTIAL.** Two ordinary release guests passed the descriptor lifecycle. The authenticated KVM session rejected an application’s publication and retirement calls, but failed orderly shutdown with one service description and one reference. The complete release qualification did not pass. Immutable shared mappings are **BLOCKED**, and Qalculate was **NOT_RUN**.

The bootstrap handoff accepts a retained writable service FD and the generation returned by publication. The kernel checks the caller's bootstrap identity, binds the operation to the service description and registration, and revalidates the caller, registration and expiry at completion. Under the VFS lock, the service compares the supplied generation to the descriptor's object ID and resolves the manifest destination. Tmpfs requires the same mount, named inode and seal before acknowledging. A rejected acknowledgement leaves the name linked. An accepted withdrawal unlinks the name; existing handles continue to own and read the inode. No new deployment or filesystem owner participates.

The optional second manifest input is `/mnt/mapnext`: exactly 18,664 bytes, byte i equal to (17*i + 11) modulo 251. When provisioned alongside the unchanged QT-15 input, init publishes both in sequence, retains the original staging descriptor across replacement and retains a reader across explicit retirement. The fixture checks both contents through EOF, denial of mutation, failed old-generation and mismatched-generation withdrawal, successful exact withdrawal, missing pathname, and rejected replay. The staged second input must match its own pinned digest.

The ordinary kernel was built with `cargo build --offline --release -p sunlight-kernel`. The one-vCPU KVM serial log is `target/helios-qt-16/kvm/serial.log`. The authenticated shell ran a separate native executable with a writable service FD: both management calls returned EPERM and the program exited zero. The shell independently observed the retired name absent. The first TCG run passed the descriptor fixture but timed out between login and the graphical session switch.

| Closing object | Mount totals before (inodes, data pages, index pages) | Mount totals after |
| --- | --- | --- |
| 625 (replacement) | 624, 13, 5 | 623, 8, 4 |
| 624 (original) | 623, 8, 4 | 622, 3, 3 |

Each close released exactly one tmpfs inode, five data slots and one index slot. These are VFS provider units. The release provider packs 128 slots into a private anonymous mapping and only unmaps an empty chunk. The counters do not establish six individual PMM frees. Neither generation's inode remained charged, but shutdown reported one kernel service description with one reference and rejected settlement before S5. The shutdown snapshot does not identify its owner. The two storage parents were still active at that snapshot, each with zero mapping users and 20,480 retained DMA bytes. No terminal parent accounting is claimed.

The existing private mmap path populates independent frames. The sealed tmpfs slots have neither an exported shared backing identity nor a VM reference that outlives a descriptor. No shared-file request was admitted, and no new Qalculate result is inferred from the independent Wayland test. The next investigation is to correlate the remaining kernel description with its FD owner at shutdown and account for provider-chunk frame retention separately from inode reclamation.

The [results ledger](helios-qt-runtime-retirement-results.json) separates fresh guest, host, and historical results.
