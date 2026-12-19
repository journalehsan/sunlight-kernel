# SUNLIGHT-TIME-HR-06A.4 — Final acceptance review

PASS for syscall 196 and the native ipc_recv_until SDK within the qualified native release envelope. No concrete IPC-specific blocker or confirmed IPC defect remains. This review supersedes the earlier blanket integration hold for standalone and diagnostic use. Production consumer qualification remains open.

## Evidence and counting

A1 carries forward A’s 1,320 samples. A2 supplies the 480 intervals and quiet-window observations; A3 supplies 104 replacements per topology. S1 provides independent ordinary periodic and one-shot controls. S2’s five qualifying guests supply 2,560 burst deliveries, 20 STOPs and 440 absolute samples; its mixed guest is excluded. The latest host total is 537 passing, zero failures. Earlier host totals exercise overlapping suites. No cumulative pass count or pooled latency distribution is inferred. All guest executions and host regression passes predate A4; current execution consisted of source, ledger and serial reconciliation.

- A — [report](sunlight-time-hr-06a.md), [ledger](sunlight-time-hr-06a-results.json)
- A1 — [report](sunlight-time-hr-06a1.md), [ledger](sunlight-time-hr-06a1-results.json)
- A2 — [report](sunlight-time-hr-06a2.md), [ledger](sunlight-time-hr-06a2-results.json)
- A3 — [report](sunlight-time-hr-06a3.md), [ledger](sunlight-time-hr-06a3-results.json)
- S1 — [report](sunlight-kernel-stability-01.md), [ledger](sunlight-kernel-stability-01-results.json)
- S2 — [report](sunlight-kernel-stability-02.md), [ledger](sunlight-kernel-stability-02-results.json)

## Original acceptance criteria

Run names refer to the named ledger and the matching run directory under its evidence root. PASS applies to the stated behavior. Each row has no outstanding primitive evidence requirement.

| Criterion | Required behavior | Observed evidence | Location | Status |
|---|---|---|---|---|
| Absolute monotonic deadline | Use syscall 194 time in ns, preserve the target on replay, serve queued work before checking expiry. | Release target/return pairs and same-task crossing. | A runs/final-auto-pc2; A2 cross2-1 | PASS |
| Genuine blocking | Park on a future empty receive until an owner wakes the task. | Zero receiver dispatches during quiet windows; matched receiver counter held at 2. | A2 interrupts, matched4-1 | PASS |
| Delivery ownership | Deliver once with the ordinary reply target and intact message identity. | Matched sender enqueue, claim, replay and reply; 56/56 extended fixture replies. | A2 matched4-1; A3 qualified_diagnostic_delivered | PASS |
| Timeout ownership | Claim only a due, still-pending generation; preserve a later message. | Timeout before enqueue before replay observed in 14 freeze and 22 jump cases; subsequent receive matched. | A runs/diag-02-freeze-ovmf2 and diag-02-jump-ovmf2 | PASS |
| FIFO | Pop queued requests in order across wait boundaries. | 61001 then 61002, depths 2 then 1; two-producer loaded ordering. | A2 cross2-1; A runs/load-auto-pc2 | PASS |
| No early absolute timeout | User timeout return must be at or after the encoded target. | 1,320 historical samples and 440 in five subsequent qualified guests, zero observed early. | A1 historical_absolute_timeout_samples and historical_absolute_early_completions; S2 native_ipc | PASS |
| Cancellation | Authorized signal interrupts a pending receive once; a stale expiry cannot wake its successor. Preserve legacy call cancellation. | Signal 28 interrupted serial 158; successor 167 remained pending across the old target. Extended series had 52 interruptions. | A2 cross2-1; A3 qualified_diagnostic_waits | PASS |
| Endpoint destruction | Revoke authority and close pending peers without transferring their state. | 52 registered disconnections; request 555 returned PeerClosed. | A3 qualified_diagnostic_waits; S2 native_ipc, HR06-TX id=555 | PASS |
| Process termination | Retire pending or committed state on exit, with no user return or replacement delivery. | Post-commit kill, sender PeerClosed, reap 137; four pending terminations in extended ledger. | A runs/diag-03-delivery-cut2; A3 qualified_diagnostic_waits | PASS |
| Task and endpoint identity replacement | Reuse slots safely across new incarnations, reject retired tokens. | 104 clean cycles each on KVM2 and KVM4, 103 repeated slot/row transitions each. Process relaunch changed VM generations. | A3 extended-kvm2-02 and extended-kvm4-02, qualified_extended_cycles | PASS |
| Bounded deadline resources | Share the indexed heap with sleep, reject excess registrations atomically and bound BSP work. | 512 entries, 32 expiries per batch, deterministic capacity and mixed ownership tests; native populations within admission. | A shared_capacity, expiration_budget, host_suites | PASS |
| Runtime clock recovery | Maintain public time and pending wait ownership across source retirement and event demotion. | Eight equal-deadline waits per injected run, six receives and two sleeps; close, interrupt, delivery and expiry settled with empty heap. | A runs/diag-freeze-ovmf2 and diag-jump-ovmf2 | PASS |
| Legacy compatibility | Retain relative timeout, receive, try-receive, call and reply behavior and rights. | Matched legacy samples in both release modes; legacy synchronous calls and replies to native receivers; SDK suite. | A runs/pc-auto2 and pc-periodic2; S2 regressions | PASS |
| Native release qualification | Exercise ordinary release selection, SDK, desktop, reap and settled S5. | Five passing IPC guests across PC KVM2/4, Q35 KVM2, periodic override and masked coarse control. | S2 coverage and native_ipc; S1 native_ipc | PASS |
| Event-driven cadence | Keep rational epoch through idle and burst traffic, service due work and STOP. | 120 intervals at each of 24, 30, 60 and 24000/1001 fps, 480/480 with no missed interval. | A2 cadence, events2-3 | PASS |
| Resource settlement | Account for each fixture message, receipt, task, endpoint and registration after retirement. | 216 waits, 212 consumed returns and four terminations; heap and fixture endpoints restored. Two system-wide FIFO entries in KVM2 relaunch unidentified. | A3 qualified_diagnostic_waits, extended-kvm2-02 and extended-kvm4-02 | PASS |

## Incident disposition

No incident establishes an IPC defect. The exclusions below apply to the individual attempt or transaction. Independently qualified runs cover the primitive gates.

| Incident | Location | Effect and missing evidence | Tracking |
|---|---|---|---|
| Ring-0 #13 (17 attempts) | S1 historical_incidents; A3 historical_fault | Each affected run fails guest health, even with subsequent progress. Known diagnostic IRETQ site and error 0x8b40 do not identify the first corrupting operation, fault CPU or rejected return frame. | Kernel stability; excludes affected runs from release credit. |
| Candidate queue panic | A1 auto2-02; S1 historical_incidents | Panic at candidate_queue.rs:24 after idle case 6 prevents completion and settlement for auto2-02. Trigger and prior queue state unavailable. | Kernel stability; no demonstrated link to #13. |
| STOP 30016 | A3 historical_fault; A2 sender_timeout | Caller observed Timeout; that transaction cannot pass a delivery/reply or settlement gate. No receiver terminal evidence. Guest was already unhealthy. | Open transaction incident; no demonstrated IPC or scheduler defect. |
| Runtime demotion | S2 native_ipc / ipc-pc-kvm4-auto-02, serial.log:1598 | Mixed guest cannot count toward continuous one-shot qualification. Retirement trigger and a wait serial spanning this transition unavailable. | TIME-HR recovery reliability; fallback succeeded. |
| Dispatch latency | A runs/load-auto-pc2 and load-periodic-pc2; A1 measurement discussion | Loaded median submission-to-return 169.8/170.0 ms; ready-to-dispatch medians 0.070/89.33/179.32 ms at 0/1/2 workers. No violated primitive latency bound or invalid run. Host versus guest contributions unavailable. | SUNLIGHT-SCHED-PERF-01; measure runnable delay, host scheduling and IPI delivery separately. |

## STOP transactions

S2 ordinary serials use repeated STOP ID 18446744073709551615. This review regrouped receipts within each qualifying guest by ID and payload timestamp: four distinct submit → delivered → reply-complete sequences per guest, 20 total. Submit precedes the synchronous SDK call; receiver validation proves delivery and caller ID match proves reply completion. A receive timeout can precede later FIFO delivery. Cancellation is a distinct SDK outcome; 556 records kill/reap/empty, not a cancellation return. For 30016 the BSP reached its legacy 2 s call after the pending handshake. The caller timed out. Admission/enqueue, claim, dispatch, delivery, reply attempt, cancellation and final retirement cannot be reconstructed. The prior #13, flat CPU 1 arrival samples, later peer progress and host SIGTERM are guest-health evidence only. See target/time-hr-06a1/replacement-auto4/serial.log:1720–1758 and A2 matched4-1 for a successful diagnostic comparison.

## Runtime recovery

In target/kernel-stability-02/ipc-pc-kvm4-auto-02/serial.log:1598, periodic readback confirmed ACPI PM fallback after probe start. All 88 sampled absolute returns met their deadlines and successive sample windows advanced monotonically. Burst/STOP assertions and S5 completed with no observed loss. Ordinary serial cannot identify a pending registration at the instant of demotion or prove continuous monotonicity between samples. The controlled A freeze/jump runs supply the pending-wait evidence. Track the spontaneous retirement separately: capture the supervision inputs and reason at first retirement and correlate source continuity and event readback. Boot frequency refusals are separate observations.

## Current compatibility

Reviewed HEAD 417865056 against primitive introduction 5d3dcecc7. ipc/src/lib.rs (IpcRecvUntil = 196, ipc_recv_until) retains deadline in RDI, owner token in RSI and the ordinary message return registers. kernel/src/arch/x86_64/syscall.rs (ipc_recv_until, ipc_recv, ipc_call, destroy_owned_endpoint) retains receive-right and caller-owner checks, FIFO precedence, legacy entry points and revocation. kernel/src/ipc/mod.rs and sched/sleep.rs retain generation-bound reply, park, interruption and exit cleanup; later HR trace fields are diagnostic. sched/deadline.rs retains the shared 512/32 limits. The clock_event changes publish diagnostic state; the ordinary LAPIC admission, periodic override and runtime recovery remain in place. S2 release receipts verify actual selection and the same release ELF across profiles.

## HR-06B readiness

| Consumer | Decision | Minimum evidence |
|---|---|---|
| Standalone native IPC | READY | Qualified ABI, lifecycle, deadline and settlement criteria below suffice for standalone consumers within the tested envelope. |
| Diagnostic UI event loop | READY TO IMPLEMENT | Primitive and cadence evidence suffice for an isolated diagnostic consumer with explicit opt-in and existing default path. |
| Opt-in native UI | CONDITIONAL | Implement and exercise the real UI loop first: input delivery, absolute cadence under traffic, stop/reply, close and resource settlement in a healthy native guest. Fixture coverage alone does not qualify that integration. |
| Default production UI | BLOCKED | Requires qualified opt-in UI behavior on supported release paths and disposition of the relevant outstanding guest-health risk for default rollout. Historical STOP has no proven transport fix requirement. |
| Multimedia production | BLOCKED | Requires consumer-specific presentation/AV timing, delivery under load, stop and teardown evidence against existing media requirements. The frame fixture does not exercise playback. |

Recommended next implementation milestone: TIME-HR-06B diagnostic-only native UI event loop. Preserve the existing default while collecting consumer receipts.
