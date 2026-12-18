# SUNLIGHT-KERNEL-STABILITY-02 — Kernel crash reporting and health diagnostics

2026-12-19 · **PASS for diagnostics and representative coverage.** · [Machine-readable results](sunlight-kernel-stability-02-results.json) ·
[Stability-01 baseline](sunlight-kernel-stability-01.md). Raw artifacts, raw
serial, QMP screenshots, command lines, logs and intermediate attempts are in
`target/kernel-stability-02/`. The original baseline and incident ledger remain
separate. This qualification concerns diagnostic coverage on one virtual host.

## Inventory and failure boundary

| Existing facility | Reliable observation | Limitation addressed or retained |
| --- | --- | --- |
| x86-64 IDT, exception stack and double-fault IST | #0, #6, #8 and #13 logged vector, RIP, RSP, error and debug frame including selectors and flags. Unhandled #14 logged CR2 and decoded error. | No fault CPU or build correlation. The interrupted frame is **not** the rejected IRET target. Neither saved stack pointer is dereferenced. Recoverable stack growth, demand paging, swap and CoW still return before fatal reporting. |
| Current task and CPU | CPUID initial xAPIC ID maps through immutable Limine topology. Online mask is published during startup. | Previous PID lookup tried the scheduler lock, then could lock a core or scan process state; `usize::MAX` conflated unavailable identity with a number. The new observer reads the most recent scheduler selection atomically. During handoff this need not identify the instruction owner. |
| Panic/OOM and COM1 | Existing one-winner framebuffer, location, fixed font and support QR, best-effort panic serial and halt. | Normal serial locks and polls the UART; even the panic try-lock cannot bound the existing UART send. Existing framebuffer and panic text remain first. The new supplement does not render panic text or inspect the heap. It cannot guarantee progress through the pre-existing panic renderer. |
| Time and scheduler | BSP global 100 Hz tick, shadow-clock epoch and degradation state, owner flags, per-core timer ticks/context switches, idle accounting, diagnostic scheduler dumps and optional HR traces. | The ordinary tick is a coarse observation, may lag, and may stop advancing. Scheduler internals and retrying snapshots are unsuitable to consult in a fault. Ordinary release lacked a last arrival per logical CPU. |
| Boot and host | Firmware, CPU map, time admission, selection and service receipts; QEMU harnesses, evidence hashes, strict health and expected exception checks. | The boot banner used a literal debug profile and a development label. Timestamps and revision alone do not identify dirty builds. The strict guest driver now also rejects structured faults. No new userspace diagnostic interface or persistent crash store. |

## Serial contract and overhead

The linker emits a 20-byte GNU build ID, kept in the read-only load segment.
The link asserts the expected note size. `[KBUILD]` and `[KCRASH]` use the
same 40 hex digits as `readelf -n`. Use the retained ELF SHA-256, extracted ISO
payload, run directory, firmware, command, topology and clock selection with
this identifier. It is a correlation key, not an authentication check. The
complete release feature set comes from the build script and is retained in
the JSON; the serial feature prefix is sanitized and capped at 64 bytes plus
a trailing `~` if clipped. The boot field is the parsed clockevent request,
never arbitrary command-line text. The profile is Cargo's build profile.

Sanitized example from the 2-CPU R2D **expected user exception**, with PID
and addresses replaced for illustration:

```text
[KCRASH] v=1 kind=invalid-opcode vector=6 build=a2e51b42be6b1598cf22a88ec22cf626aae5707c cpu=1 pid=42 tick=52 online=0x3 ring=3 rip=0x401000 rsp=0x7000 cs=0x2b ss=0x23 flags=0x10202 err=na source=ticks event=lapic-periodic boot=default profile=debug features=default,mm2a_test_injection,pin_release_r2d_test,pin_release_tes~
```

`na` means unavailable or not applicable. Zero is data, including CPU 0,
tick 0, vector 0 and a hardware error code of zero. #0/#6 have no hardware
error; the legacy line retains its zero placeholder. Panic and OOM have no
exception frame. `online` is a logical CPU mask, not a liveness verdict.
The selected source and BSP event mode reflect published software state
at observation, not fresh hardware readback; early boot can report `na`.
The event field does not claim every AP uses the BSP's one-shot carrier.

The exception path emits the existing fault and decoded frame first, then
the supplement under one bounded serial acquisition. No scheduler or IPC
operation, allocation, filesystem, stack walk, message payload, credential,
arbitrary memory read or callback into normal logging is needed by the new
reporter. One 512-byte line buffer is reused; formatting reserves room for
` truncated=1` and LF. Only fixed types and bounded strings enter it. A
single attempt has up to 256 serial try-locks and 262,144 line-status reads
**total** for the group. Contention can lose the whole group and a stalled
UART or host stop may leave a partial line without a suffix. This is a bound
on work, not on device latency. Nested reporting cannot wait forever on its
own serial lock. No fault continuation or new recovery path was added.
User termination codes, kernel halt loops and the expected mapping fixture
remain distinct from diagnostic output.

Each 64-byte aligned per-CPU slot mirrors the scheduler PID and existing
switch total at their update points and stores the current global tick on
ordinary timer entry. This is 4 KiB for 64 slots, one relaxed tick load and
store per arrival, and a relaxed store for each task selection or switch
counter update. The existing CPU lookup is reused. There is no added per-tick
serial traffic. Fatal reports and ACPI shutdown sample at most 64 online
slots under the same bounded UART budget. `last_timer=na` means no observation;
a repeated tick, stale sample or a missing line does not prove CPU failure.
Snapshots are independent atomic loads, not a simultaneous barrier across CPUs.
No throughput or latency improvement is claimed.

## Native IPC and incident separation

The existing transport uses pending call generations and matches the reply
to its target before settling a caller. Absolute receive waits additionally
have deadline ownership and diagnostic wait serials. The HR06 diagnostic
fixtures can capture claim, wake and ledger state; those internal identities
are not generally exported to an ordinary process. No syscall or capability
change was needed.

The opt-in `transaction_receipts` probe feature annotates selected fixture
calls with `HR06-TX v=1`. Correlate within a guest by message ID **and**
the timestamp already carried in the message. For ordinary frame-loop STOPs,
ID `18446744073709551615` repeats; do not join just by ID. Submission is
immediately before the SDK call, not proof of enqueue. Delivery follows
receiver validation; reply completion follows caller return and ID match.
Timeout, cancellation and peer closure are separate SDK outcomes. Message
555 checks endpoint closure. For 556, kill, reap and an empty poll are
reported separately with no invented cancellation receipt. The existing
receive races can time out on the first wait and still deliver the message
on the next one; a receive timeout is not a failed synchronous call.
The observer also supports the existing diagnostic 30016 fixture, which was
not rerun as a production workload. The probe logs no tokens or message
contents beyond the fixture identifiers. Logging adds work at these probe
boundaries; these runs do not measure comparable latency.

`tools/time_hr06a/health.py GUEST_DIR KERNEL_ELF` checks the release boot
ID against the ELF, separates guest failure from transaction stages, and
checks shutdown CPU coverage. The ledger also checks clock retention, exact
ISO and ELF hashes, desktop/probe checkpoints, settlement, S5 and QEMU exit.
A fault disqualifies a guest even with later progress. Missing progress is
not evidence of a transport defect. The driver uses the ordinary strict
health gate; R2D is assessed independently.

## Verification

Host total **537 passed, zero failed**: kernel library 255 (including five
new formatter tests), native SDK IPC 194, libc time 12, absolute ownership,
queue and syscall boundaries 12, clock recovery/supervision/plan/policy 26,
topology and scheduler 35, and three guest record tests. Tests cover zero vs
missing, exact vector/category, clipping and line reuse, concurrent independent
records, mixed identities, missing CPUs, guest faults and transaction
separation. The serial hardware arbitration itself was not stress-tested.
The broad libc suite was not substituted for the focused time tests.

All **4/4 TCG** guests passed their debug exit gate (33): Phase B SMP/reap
and R2D on two and four CPUs. Each R2D guest preserved the legacy #6 and
Ring3 frame, matched the exact debug ELF, reported the same PID/RIP/RSP,
terminated with code 132 and continued through lifecycle assertions.
These are not S5 runs. No deliberate ring-0 defect, panic or OOM was induced.
The first release compile rejected private re-export visibility; the corrected
build and both logs are retained.

The release ELF SHA-256 is
`3c25d6d781ad08c9eaa23caae8d6ecdba4b4deb9a677d0ed59abba2749352c90`,
build ID `7728954b797aee5f625da0039588034614a682b5`. The ordinary
`native_document_viewer` release uses default features. Both Limine ISOs
were extracted and compared byte-for-byte with the ELF. Boot parameters
are `kaslr: no` and `clockevent=auto` or `periodic`; the deliberate coarse
control masks invariant TSC in QEMU. No scheduler, affinity, timeout, clock
admission or delivery policy was changed.

The desktop driver reuses Stability-01 with the new fault marker, fresh
disposable disks, keyboard login, 20 seconds of idle, thermald progress,
Terminal, `uptime`, close policy, exit 143, reap, desktop restore and
authenticated console shutdown. Separate fresh IPC guests verify the existing
SDK assertions, foreground exit and reap, VFS settlement and S5. Each guest
has its own command, serial, QEMU log and results. Some independent guests
ran concurrently on the host; calibration variation cannot be attributed to
a particular cause from these observations.

| Release configuration | Source / event retained through S5 | Desktop PASS | Native IPC PASS |
| --- | --- | --- | --- |
| PC BIOS KVM2 auto | TSC / LAPIC one-shot | pc-kvm2-auto-01 | ipc-pc-kvm2-auto-01 |
| PC BIOS KVM4 auto | TSC / LAPIC one-shot | pc-kvm4-auto-04 | ipc-pc-kvm4-auto-03 |
| Q35 OVMF KVM2 auto | TSC / LAPIC one-shot | q35-kvm2-auto-01 | ipc-q35-kvm2-auto-01 |
| PC BIOS KVM2 periodic | TSC / LAPIC periodic | pc-kvm2-periodic-01 | ipc-pc-kvm2-periodic-01 |
| PC BIOS KVM2 coarse | ticks / LAPIC periodic | pc-kvm2-coarse-01 | ipc-pc-kvm2-coarse-01 |

Of **15 attempts**, 15 reached the desktop, 14 completed clean S5 with
all online CPU observations, and zero recorded unexpected exceptions or
panics. Ten passed the requested profile and workload, four were partial
and one was blocked. The five qualifying IPC guests recorded 180 races,
2,560 burst deliveries, 20 STOP transactions, 440 positive-duration
absolute timeout samples with zero early returns, and 20 killed-receiver
reaps. The additional mixed-backend guest is excluded from those totals.

All five additional attempts were on PC KVM4. Desktop 01–03 rejected
frequency qualification, ran on ticks/periodic and reached clean S5. IPC
01 had the same rejection; the strict driver stopped it before probe launch,
without S5. IPC 02 started on TSC/one-shot, then reported
`monotonic-source-retired` and confirmed periodic readback after probe
start (serial line 1598). All four shutdown samples showed ACPI PM/periodic;
the probe and S5 succeeded. This observation demonstrates fallback, not
continuous one-shot service. It remains unexplained. The final KVM4 pair
ran sequentially without other matrix guests. Do not discard the earlier
attempts or assume concurrency caused the differences.

## Historical status and readiness

Both Stability-01 file hashes were rechecked. Keep all 17 historical Ring0
#13 observations with error 0x8b40 distinct by attempt and artifact. The
known IRET boundary in a specific diagnostic ELF does not establish the
corrupting mechanism or a shared cause. The candidate queue panic in
`auto2-02` remains separate. The earlier double-fault observer and HR-05C
recovery incidents retain their prior classifications.

In `replacement-auto4`, the exception preceded foreground EXEC. CPU 1's
flat sampled arrival count does not identify the faulting CPU. The caller's
STOP 30016 timeout remains independent: enqueue, claim, receiver dispatch,
reply and retirement are unresolved. Neither later peer progress nor fresh
STOP receipts in different guests can settle that call. There is no basis
for a confirmed IPC defect or a claim of resolution. Keep **TIME-HR-06A
PARTIAL** and **TIME-HR-06B BLOCKED**. No subsequent milestone was started.

## Replay and changed files

Use the release command in the JSON, then the existing
`tools/time_hr06a/guest.py pack` on the saved ELF with a fresh output directory.
The probe build used:

```sh
RUSTFLAGS="-C link-arg=-T$PWD/services/user-space.ld -C relocation-model=static -C no-redzone=yes -C target-cpu=x86-64-v2" cargo build --locked --offline --manifest-path tools/time_hr06a/Cargo.toml --release --features transaction_receipts --target x86_64-unknown-none --target-dir target/kernel-stability-02/app
```

The evidence directory retains `desktop.py`, `matrix.sh`, `kvm4-02.sh`,
`isolated.sh`, `host.sh`, `guests.sh`, `package.sh` and `report.py`. Use a
fresh evidence root for future runs. The standalone health tests run with
`python3 tools/time_hr06a/test_health.py -v`.

- Kernel: `kernel/build.rs`, `kernel/src/{main,mm2a_host,crash_record,diagnostics,panic,sched/mod}.rs`.
- x86-64: `kernel/src/arch/x86_64/linker.ld` and
  `kernel/src/arch/x86_64/{acpi,cpu_identity,interrupts,serial,clock_event/mod,clock_event/owner,clock_event/selection}.rs`.
- Probe and monitoring: `tools/time_hr06a/{Cargo.toml,guest.py,health.py,test_health.py,probe.rs,settlement.rs}`.
- This report and its JSON ledger. Earlier in-progress changes remain in the workspace.
