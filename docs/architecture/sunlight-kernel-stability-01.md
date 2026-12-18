# SUNLIGHT-KERNEL-STABILITY-01 — Kernel stability baseline

2026-12-19 · **PARTIAL.** The baseline exercises the ordinary release separately
from diagnostic regressions. The historical ring-0 fault remains open. See
[machine-readable results](sunlight-kernel-stability-01-results.json) for every
attempt, its build and boot profile, clock source and event selection, health
checkpoints, and shutdown outcome. Raw evidence is under
`target/kernel-stability-01/`; no production code changed.

## Historical incident inventory

The ledger joins the [06A.2 report](sunlight-time-hr-06a2.md) and
[results](sunlight-time-hr-06a2-results.json) with the [06A.3 report](sunlight-time-hr-06a3.md)
and [results](sunlight-time-hr-06a3-results.json), then checks the original
serial and QEMU logs. It retains 48 guest attempts across 06A.1–06A.3, two
earlier HR-05C diagnostic incidents, and one scheduler diagnostic incident
whose original capture directory was unavailable.

| Retained incident | Confirmed observation | Missing evidence |
| --- | --- | --- |
| 06A.1 | Ten ring-0 #13 guests on PC KVM2, PC KVM4 and Q35 OVMF KVM2. Seven selected TSC/LAPIC one-shot, three selected TSC/LAPIC periodic. All reached the desktop. Launch was incomplete in nine; the KVM4 sender attempt did execute after the fault. All ten ended by host SIGTERM without S5. | Fault CPU, attempted return frame and exact boundary connecting fault and later workload symptoms. |
| 06A.2 | Six ring-0 #13 guests on PC KVM2/KVM4 with TSC/LAPIC one-shot. Five faulted before foreground EXEC, including `reuse4-1`, which later exported all probe receipts. `reuse2-2` faulted after controller reap. No clean S5 in any faulted guest. | The halt on the faulting CPU and later peer progress cannot be reconstructed completely. A completed probe receipt is insufficient to qualify either reuse guest. |
| 06A.3 | `extended-kvm2-01`: PC BIOS KVM2, TSC/LAPIC one-shot, visible Terminal, then #13 before the extended probe EXEC. The driver rejected it and stopped QEMU without S5. | Fault CPU, attempted return frame and cause. The signature recurred; the historical KVM4 timeout did not recur in this run because the workload did not launch. |
| 06A.1 candidate queue panic | `auto2-02`: PC BIOS KVM2, TSC/LAPIC one-shot, desktop and foreground workload running, then the separately recorded `memory/candidate_queue.rs:24:54` kernel panic after idle case 6. Host SIGTERM, no S5. | Concurrent queue and reclaim state at the failure; no evidence ties this panic to the #13 class. |
| HR-05C diagnostic recovery | `soak-pc4` demoted without requested injection. `life-pc4` acknowledged and wrote the local countdown after intentional delivery interruption, then retired the source without establishing continued maintenance. Both PC KVM4, TSC initially admitted, desktop and native fixture running, host stop without S5. | Cause of the spontaneous demotion and incomplete maintenance. The diagnostic TSC-deadline carrier differs from the ordinary production LAPIC one-shot path. |
| Scheduler C1.2B observer | The [prior report](../kernel/scheduler-phase-c12b-fairness.md#evidence-and-correctness) records a double fault in its diagnostic observer syscall. | Exact failed-guest profile, ELF hash, raw exception, responsiveness after the fault and shutdown are unavailable here. The passing comparison profile cannot supply those fields. |

All 17 retained #13 receipts have Ring0 in the frame and error `0x8b40`. The
06A.3 disassembly identifies `0xffffffff800000fd` and `0xffffffff80000088`
as IRETQ in the exact diagnostic ELF (SHA-256
`c6b1f031f98d0bac5203a4b1b1f894c5ac7adc8219eb66396d0fe8b0e93785ba`).
That establishes a failed return boundary. It does not identify what put
the attempted frame in that state. An unexpected fault disqualifies the
guest even if a surviving CPU later logs workload progress.

For the key KVM4 run, `target/time-hr-06a1/replacement-auto4/serial.log`
records a validated VFS stat reply and executable mapping, #13 at line 1720,
then foreground EXEC at line 1730. AP1's sampled arrival count stayed at 880
while the BSP and AP2/AP3 advanced. The fixture requested CPU 1 affinity for
the receiver and subsequently hit the existing two-second synchronous timeout
for STOP 30016. The fault CPU and last AP1 arrival time are unknown. The
failed call's enqueue, claim, receiver dispatch, reply and final settlement
are also unknown. The counter is evidence of missing observed AP1 progress,
and neither proves that AP1 faulted nor attributes the timeout to IPC,
scheduling, timer activation, or cleanup. Guest service and reaper records
continued after the fault, but host exit 0 was a SIGTERM receipt.

The 06A series retained 19 clean S5 runs, six startup profile mismatches,
four fixture coordination failures and a separate producer PREAD refusal.
These observations do not count as extra #13 cases. The historic qualified
periodic faults show the signature is not exclusive to automatic one-shot.

## Ordinary release protocol

Built from worktree HEAD `5d3dcecc7ed97fe35795583d21cfb08fffea1853` using
`cargo build --locked --offline --release --package sunlight-kernel --features native_document_viewer`.
The worktree already contained TIME-HR edits; the starting patch hash and
untracked manifest are in `target/kernel-stability-01/`. The fresh ELF
(`d9b0c52eeb74255bdb4ba830515f48f76526c049a27f11df2c01914787bc9827`)
was packed with the existing TIME-HR Limine helper into two ISOs with the
same kernel bytes and different `clockevent=` values. An early pilot used
the verified 06A.3 release ELF and is excluded from the same-build comparison.
QEMU 11.1.4 ran the PC BIOS and Q35 OVMF configurations with KVM, 2 GiB, fresh
disposable disks and identical virtual devices within a pair. The coarse
control masked invariant TSC in the virtual CPU only. No source admission
thresholds or production flags were changed.

Desktop checkpoints require service readiness and login, a visible desktop,
a 20-second no-input interval with no logged unexpected exception, and an
existing thermald timer receipt. Keyboard input launches Terminal, invokes
`uptime`, and closes the window through the display service. The close
requires the last-window and SIGTERM policy receipts, terminal status 143,
reap and application removal. For the final harness, the keyboard switches
to the native console, logs in, returns to the desktop, then requests
shutdown from the authenticated console. The driver checks VFS settlement,
the S5 write, zero QEMU exit and absence of unexpected exceptions. Thermald
logs one 10-second summary per service start; it is evidence of timer
progress, not a per-CPU interrupt measurement.

Early trials are retained with their exact boundaries. The first driver
expected a second thermald startup summary. Another expected exit status
zero instead of the normal display policy status 143. Subsequent pilots
reaped Terminal but could not establish immediate reopen, or failed to
confirm the menu pointer action. A stalled harness step and QEMU SIGTERM
establish neither a successful shutdown nor a guest shutdown failure.

## Ordinary release results and backend comparison

| Profile | `clockevent=auto`: selected source / backend | `clockevent=periodic`: selected source / backend |
| --- | --- | --- |
| PC BIOS KVM2 | PASS · TSC / LAPIC one-shot · `pc-kvm2-auto-04` | PASS · TSC / LAPIC periodic · `pc-kvm2-periodic-02` |
| PC BIOS KVM4 | PASS · TSC / LAPIC one-shot · `pc-kvm4-auto-02` | PASS · TSC / LAPIC periodic · `pc-kvm4-periodic-02` |
| Q35 OVMF KVM2 | PASS · TSC / LAPIC one-shot · `q35-kvm2-auto-02` | PASS · TSC / LAPIC periodic · `q35-kvm2-periodic-02` |
| PC BIOS KVM2, invariant TSC masked | PASS · coarse ticks / LAPIC periodic · `pc-kvm2-coarse-02` | Outside the comparison |

The three qualified pairs used byte-identical kernels, the same CPU topology
and firmware within each pair, and the same desktop workload. The additional
Q35 automatic pilot (`q35-kvm2-auto-01`) recorded `Err("frequency")` and
selected coarse periodic before login. It made desktop and application
progress, but the harness stopped without S5. It has no one-shot or full
workload credit. Source refusal and a failed pointer checkpoint are separate
observations. The deliberate coarse control used the same unmodified kernel
and reached S5.

Of **16 desktop attempts**, seven passed and nine were partial. The nine
partial guests booted and reached the desktop, but the harness stopped them
without S5; all nine host SIGTERM receipts are retained. Across the desktop
and native IPC runs, **20/20 reached the desktop, 11/20 completed clean S5,
and 0/20 logged an unexpected exception**. All 11 clean shutdowns include
VFS settlement and normal QEMU exit. The four guest regression results
using TCG are counted separately. The paired runs support functional
operation under both backends within this workload. They do not establish
equal failure rates or general hardware stability.

## Existing regressions

| Area | Fresh evidence |
| --- | ---: |
| Kernel library, including exit/reply lifetime and candidate queue tests | 250 passed |
| Native SDK IPC, native libc time | 194 + 12 passed |
| Deadline ownership, indexed queue, syscall boundaries | 3 + 6 + 3 passed |
| Clock recovery, supervision, event planning, production selection | 12 + 9 + 3 + 2 passed |
| CPU topology, scheduler handoff/requests/quantum, timer and fairness | 7 + 7 + 5 + 6 + 6 + 4 passed |
| Phase B scheduler/SMP and process reap | 2/2 TCG guests passed, at 2 and 4 CPUs |
| R2D expected exception and lifecycle | 2/2 TCG guests passed, at 2 and 4 CPUs |
| Native IPC through ordinary update, exit, reap and S5 | 4/4 KVM guests passed |

Host total **529 passed, zero failed**. The four TCG guests exited via the
established debug gate (33), not ACPI. Each R2D guest logged the intended
Ring3 invalid opcode, code 132 and continued through the lifecycle assertions.
These user exceptions remain in serial and are distinct from a ring-0 fault.
The fresh release native IPC replays passed on PC KVM2/KVM4 TSC one-shot,
PC KVM2 TSC periodic and PC KVM2 coarse periodic. They use the retained
06A.3 native SDK probe with unchanged assertions. Each replay retained 36
validated receive races, four 128-message bursts plus four validated STOPs,
88 positive-duration absolute timeout samples, and four killed-receiver
reaps. Across the four guests these subsets total 2,208 delivered messages,
352 timeout samples with zero early returns, and 16 killed-receiver reaps.
The broad libc suite had
two `secret_store` stalls in prior qualification; only its 12 time tests
were rerun. The historic ownership compile missing the SDK dependency and
the corrected passing invocation remain separate. These are current runs,
not additional unique coverage to add to the prior 511-host-check result.

## Health decision and follow-up

`PASS` requires the intended workload and cleanup. `FAIL` requires an
independent correctness or stability failure. `PARTIAL` marks inaccessible
required evidence, `BLOCKED` an unavailable prerequisite, `INTERRUPTED`
external pre-completion termination, and `NOT_RUN` a workload that did not
execute. A driver stopping QEMU after a checkpoint failure is recorded
separately from the reason the checkpoint was missed. The historical
16 interrupted terminations retain their original classification.

Keep TIME-HR-06A **PARTIAL**. Previous native ownership and deadline evidence
remains useful, and current ordinary runs add regression evidence. The
historical unhealthy guest and STOP transaction remain unexplained. Keep
TIME-HR-06B **BLOCKED**; the baseline does not authorize integration or
feature migration. Short observations on this host cannot establish that
an intermittent fault is gone or estimate a reliable rate.

In a separate diagnostic qualification, capture the first exception's
CPU and attempted return frame, the local interrupt/return context, and
fresh peer CPU progress before teardown. Keep auto and periodic images
matched, including PC KVM2/KVM4 and Q35 OVMF, and treat frequency rejections
as separate outcomes. Retain full workload and S5 receipts. To resolve
the failed-call question, correlate the original caller and receiver stages
through retirement; investigate the candidate queue panic independently.
