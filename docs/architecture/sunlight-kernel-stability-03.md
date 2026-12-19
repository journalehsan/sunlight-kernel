# SUNLIGHT-KERNEL-STABILITY-03 — Incident correlation and native release baseline

December 19, 2026 · **PARTIAL.** The two new reports match each other at an
exact-build return boundary. The old faults have a different signature, and
the mechanism that produced either set is still unknown. Ordinary release
and diagnostic application results are assessed separately. See the
[machine-readable ledger](sunlight-kernel-stability-03-results.json) and
`target/kernel-stability-03/` for guest commands, logs, screenshots, artifacts,
disassembly, and replay scripts. No production code or crash reporting changed.

## Incident comparison

The original [Stability-01 ledger](sunlight-kernel-stability-01-results.json),
[Stability-02 ledger](sunlight-kernel-stability-02-results.json) and
[HR-06B ledger](sunlight-time-hr-06b-results.json) retain their clean, failed,
and incomplete attempts in place. Their original evidence roots are unchanged.
The new ledger indexes the 17 historical and two HR-06B faults independently.
The KCRASH and KBUILD identities match the GNU note for both new incidents.
Both pairs of historical auto/periodic ISOs were extracted; within each pair
the kernel payloads matched byte for byte.

| Build | Exact ELF SHA-256 | GNU build ID |
| --- | --- | --- |
| A: HR-06A diagnostic | `c6b1f031f98d0bac5203a4b1b1f894c5ac7adc8219eb66396d0fe8b0e93785ba` | Unavailable; retained ISO/ELF hashes establish identity |
| B: HR-06B trace | `aa0472b5bed9abf55fe5555d1c087ff3394d010b84de16065778cabf6a6008e5` | `1b422de8b7e56cbcd6a7cb6bd789a9a2779af417` |

Each matrix row is a distinct guest. All used KVM, selected TSC, recorded a
ring-0 general protection fault (vector 13) at an `iretq` independently
verified in its exact ELF, and ended by host SIGTERM without S5. `fd` and
`88` are the suffixes of `0xffffffff800000fd` and `0xffffffff80000088`.
For build A, clock mode comes from boot selection and the diagnostics are
HR-06A SMP timing plus the standalone IPC fixture. For build B, mode comes
from the fault record and the kernel adds the Clock Display feature; the
wait-trace Clock is staged on a disposable disk. `Pre-EXEC` means Terminal
was visible before the fault, with no foreground EXEC receipt at the time.
`—` is unavailable, including the legacy unknown PID sentinel; CPU `0` is
a valid observation. Ticks are the coarse kernel counter, not high-resolution
monotonic nanoseconds. No row has a fault-time nanosecond timestamp.

| Milestone / guest | Build | Board / firmware, vCPUs | CPU / PID | RIP | Error | Tick | LAPIC | Phase |
| --- | --- | --- | --- | --- | --- | ---: | --- | --- |
| A.1 `early-auto2` | A | PC BIOS, 2 | — / — | `fd` | `0x8b40` | — | One-shot | Pre-EXEC |
| A.1 `final-auto4` | A | PC BIOS, 4 | — / — | `88` | `0x8b40` | — | One-shot | Pre-EXEC |
| A.1 `final-cadence2` | A | PC BIOS, 2 | — / — | `fd` | `0x8b40` | — | One-shot | Pre-EXEC |
| A.1 `final-fifo2` | A | PC BIOS, 2 | — / — | `fd` | `0x8b40` | — | One-shot | Pre-EXEC |
| A.1 `final-periodic2` | A | PC BIOS, 2 | — / 42 | `fd` | `0x8b40` | — | Periodic | Pre-EXEC |
| A.1 `final-stress-periodic2` | A | PC BIOS, 2 | — / — | `fd` | `0x8b40` | — | Periodic | Pre-EXEC |
| A.1 `replacement-auto2` | A | PC BIOS, 2 | — / 42 | `fd` | `0x8b40` | — | One-shot | Pre-EXEC |
| A.1 `replacement-auto4` | A | PC BIOS, 4 | — / — | `fd` | `0x8b40` | — | One-shot | Pre-EXEC; probe later progressed |
| A.1 `replacement-ovmf2` | A | Q35 OVMF, 2 | — / — | `fd` | `0x8b40` | — | One-shot | Pre-EXEC |
| A.1 `replacement-periodic2` | A | PC BIOS, 2 | — / — | `fd` | `0x8b40` | — | Periodic | Pre-EXEC |
| A.2 `compare2-1` | A | PC BIOS, 2 | — / — | `88` | `0x8b40` | — | One-shot | Pre-EXEC |
| A.2 `events2-2` | A | PC BIOS, 2 | — / — | `fd` | `0x8b40` | — | One-shot | Pre-EXEC |
| A.2 `matched4-2` | A | PC BIOS, 4 | — / — | `88` | `0x8b40` | — | One-shot | Pre-EXEC |
| A.2 `matched4-4` | A | PC BIOS, 4 | — / — | `fd` | `0x8b40` | — | One-shot | Pre-EXEC |
| A.2 `reuse2-2` | A | PC BIOS, 2 | — / — | `fd` | `0x8b40` | — | One-shot | After probe controller reap |
| A.2 `reuse4-1` | A | PC BIOS, 4 | — / — | `88` | `0x8b40` | — | One-shot | Pre-EXEC; probe later progressed |
| A.3 `extended-kvm2-01` | A | PC BIOS, 2 | — / — | `fd` | `0x8b40` | — | One-shot | Pre-EXEC |
| B `trace02` | B | PC BIOS, 2 | 0 / 42 | `fd` | `0xa6d0` | 1093 | One-shot | ELF acquisition; before Clock entry |
| B `trace03` | B | PC BIOS, 2 | 0 / 42 | `fd` | `0xa6d0` | 1029 | Periodic | ELF acquisition; before Clock entry |

- **Confirmed matching signature:** `trace02` and `trace03` share the exact
  kernel and staged application bytes, #13/ring 0, instruction, error, CPU
  and reported PID. Their ticks, stack pointers and clock-event backends
  differ. This signature can occur under either backend.
- **Similar but insufficient:** all 19 show a failed return instruction.
  Sixteen old records precede foreground EXEC, like the new pair. That
  common phase and instruction class do not establish a shared mechanism.
- **Different signature:** build A has 13 receipts at `fd` and four at `88`,
  all with `0x8b40`. None matches the exact build-and-error signature of
  build B. The candidate queue panic in `auto2-02` (separate early ELF), the
  `replacement-auto4` STOP 30016 timeout and the uncommanded `soak-pc4`
  demotion remain independent outcomes. STOP's enqueue, claim, dispatch,
  reply and settlement remain unknown. A flat prior AP1 counter does not
  identify the earlier fault CPU. `life-pc4` maintenance remains unproven.
- **Missing build identity / incomplete record:** no exact failed ELF or raw
  exception was recovered for the C1.2B observer double fault. HR-05C has
  retained ISO identities but no verified ELF identity in that ledger. The
  earlier 17 #13s have exact ELF hashes; they lack fault CPU and tick, and
  15 lack PID. All 19 lack the attempted return frame.

KCRASH materially improves attribution: it ties the exception to one ELF,
logical CPU, sampled scheduler PID, global tick, online mask and clock
publication; KHEALTH adds recent per-CPU timer and switch samples. Both new
records report `online=0x3`, `cs=0x8`, `ss=0x0`, `flags=0x10046`. Terminal
PID 42 was visible and the loader was acquiring the foreground ELF. The
mirrored PID is a scheduler observation, not proof of the instruction owner
during handoff. The saved frame describes the fault, not the rejected target.
The online mask and snapshot do not prove post-fault liveness. Neither run
recorded Clock entry, so there is no evidence that its event loop, animation
or worker caused the fault.
