# SUNLIGHT-TIME-HR-04B — final periodic deadline qualification

**04B PASS. HR-04 PASS on the qualified periodic backend. HR-05 ready for isolated integration. No hardware event mode enabled.**

25 successful guest runs and five retained failed attempts. The 20 successful instrumented KVM guests reconciled **3,843 registrations = 3,306 expirations + 537 cancellations**. Zero final queue entries and live waits. No production changes. 423 host passes.

2026-12-18. [Machine-readable results](sunlight-time-hr-04b-results.json) and local evidence in `target/time-hr-04b/` (D). The [04](sunlight-time-hr-04.md) and [04A](sunlight-time-hr-04a.md) results remain separate. The retained 04A baseline has 415 host passes, 12,680 registrations, 12,497 expirations, 183 cancellations, zero left, 20,480 mixed waits, 200 lifecycle cycles and 719 identified concurrent resumes. The 512-entry heap, budget 32, HR-02C floor and recovery contract remain unchanged.

## Serialization and reachable cuts

Paths below are relative to kernel/src. Native syscall 195 in arch/x86_64/syscall.rs takes SCHEDULER before sched/sleep.rs::sleep_monotonic checks is_exiting, interprets a replay, inserts the owner and serial, publishes Pending and calls set_state(BlockedOnDeadline). The park request and SYSCALL rewind precede unlock. A blocked task may still own a CPU until handoff. Logical blocking and physical handoff are distinct.

The BSP timer in arch/x86_64/interrupts.rs takes the same lock through sched/mod.rs::tick and expire_sleeps. Successful indexed remove or pop_due linearizes retirement. Expiry compares slot/TID/incarnation/VM, pending serial and blocked state before finish_sleep publishes Expired and Ready. A live owner receives a reschedule request. Otherwise queue_process_to_core (sched/mod.rs:835) checks Ready, owning_core and queued_on_core before placement under the core guard. The coalesced remote request is flushed after unlocking. schedule_tick reacquires the scheduler guard for selection and Running publication. Receipt consumption needs another guarded syscall. A trace of Running alone cannot prove return to user code.

send_signal_generation in arch/x86_64/syscall.rs also takes SCHEDULER. SIGKILL reaches terminate_process_by_pid, native_group.rs::begin_native_group_exit retires group members, and retire_sleep clears a pending entry or discards an already awarded receipt before Finished. Ready membership is removed. An ordinary wake_for_signal wins only if removal succeeds and delivers Interrupted. reap_finished_processes and reap_process_resources check pins, current/owning and queued state and cleanup dependencies. insert_attributed_process checks completed cleanup (including Finished with cleanup cleared), watcher, retained child wait, current slots and pins, and removes old queue membership before reuse. Reap observations below are the final cleanup point immediately before publishing Reaped.

No CPU was held inside a guard awaiting another scheduler entrant. A before-registration kill has no wait to cancel. A kill between insertion and logical blocking or between pop, award and enqueue cannot acquire the guard. Either termination removes Pending first or expiry wins and termination discards the receipt or follows consumption. Repeated delivery cannot pop the old serial. An already running task can execute until its next kernel boundary. No instantaneous remote user instruction cutoff is assumed.

## Independent proposal — SUNLIGHT-VFS-LEASE-01

**Namespace Lease Ownership and Scalability Audit.** Keep the observed BIOS 27 and OVMF 28 fixture populations separate from the 512 deadline slots. The 04A rejection was stage_inheritance → Ownership(Capacity) → Again. Audit ipc/vfs_registration.rs:28–38 and prepare_namespace_inner, inheritance.rs::capture_inheritance, source_receipt and stage_inheritance under ipc/vfs_registration/, worker.rs::stage, spawn.rs:333 and transport.rs:87. Each AdmissionIdentity, including same-VM borrowers, needs its own retention. Trace the strong NamespaceBinding, exact source receipt, local lease, ownership, caller delivery, unsent reservations, rollback and retirement against the shared registration's 64 slots. Check service acknowledgement and release across worker failure, exec and exit. Keep capability checks and the separate process/thread_admission.rs limits of 32 per VM, 96 global and 512 task slots. No admission changes or requirement to exceed supported native populations.

## Termination matrix

Ten completed BIOS race guests, 32 child cycles and two seven-wait sets each. Each child kill returned waitpid 137. The controller used CPU 0 and requested CPU 1 for the child. Remote here compares the observed registration or pre-registration barrier CPU with the retirement CPU. Blocked tasks need not be resident. Rows overlap.

| Cut | Observed outcome |
|---|---|
| A before registration | 80 barrier kills with distinct CPU observations, zero wait tokens |
| B inserted before logical block | Excluded by guard. Actual sleep code exercised in host fixture with live owner retained through block and with owner released |
| C blocked and D before claim | 191 pending remote kills, including 20 recovery/control children, one indexed cancellation each |
| E expiration first | 242 awards, 174 consumed, 68 discarded by termination |
| F removed and G runnable | 68 expired entries observed queued at retirement, 255 (unqueued) at cleanup. No intervening kill inside finish_sleep |
| H before resumption | Same 68 before dispatch. Host also retires after simulated dispatch before replay and after consumption. No claim to have sampled the instruction immediately before user return |
| I cleanup and reuse | 460 final cleanup observations and 390 observed changes of incarnation on previously traced slots, one child slot per guest |
| J repeated registration | 80 repeated-wait children registered two waits each in the reuse phase. Host also ran 100 new waits at each of ten cuts/owner combinations |

473 registrations = 242 expirations + 191 killed pending + 40 interrupted. The 214 consumed receipts include 40 interruptions. All ten guests restored 39 non-Reaped tasks, two borrowers and their original free page counts. Tables retained 46 slots and free heap declined by about 180 KB per guest from startup. No residual deadline or token. This measures bounded fixture settlement, without claiming allocator caches shrink to boot size.

The feature-only 512-row event capture is read under SCHEDULER and reset per block. B event fields in serial.log are block, sequence, then [event, CPU, owner PID, TID, slot, incarnation, VM generation, wait serial, absolute target or detection ns, queued core, heap depth]. Codes 1 register, 2 cancel, 3 expire after placement, 4 first Running, 5 consume, 6 retire entry, 7 cleanup. Zero serial on ancillary events links by task incarnation and ordered history. VM identity may already be cleared at cleanup. The checker reconciles membership and identity on each removal, enforces one outcome, rejects early detection and post-cleanup references, checks reuse and queue depth. A duplicate physical queue link is guarded by scheduler membership checks. The host fixture rejects a second enqueue directly. Neither trace is a memory sanitizer.

Separately group2/group4 each terminated eight groups of one owner and two native borrower threads. All 48 registered on a different CPU from retirement and followed register → retire → cancel → cleanup. Each group delivered one waitpid 137. All 16 owners and 32 borrowers were reaped. The group counts are additional to the 473 race registrations and included in the KVM total.

## Clock replacement

freeze2, fault2, solofreeze4 and solofault4 each showed 0 → 0 → 1 for failed() before injection, immediately after successful indexed removal and after publication. The root-only test operation uses the HR-02C frozen or +3600 s source and wake_for_signal on a pending same-VM worker under one scheduler acquisition. It never waits for a clock reader. The clock can retire concurrently. After publication a real signal 28 interrupted a second worker and SIGKILL removed the blocked child. Four independent survivors reached their unchanged absolute target. Thus 28 injected registrations gave 8 Interrupted, 4 terminal cancellations and 16 successful timeouts. All four continued on degraded PM. Each first ran the normal TSC control. masked2/4 and four frequency-rejected KVM4 boots ran two fallback sets apiece. MAX in B recovery denotes no qualified epoch. No coarse control counts as replacement.

tools/time_hr04/boundaries.rs includes the real sleep, heap and Timeline code with stub core queues, process state and dispatch. A nested reader spans validation and cancellation on each side, rejects a stale publication, checks the absolute target through PM advancement and exercises post-removal signal and replay. Deterministic fixtures supplement native observations. No changes to the clock algorithm or generation contract.

## Matched contention

splitload2 and splitload4 both admitted TSC, five background workers per phase, 40 foreground waits of 5 ms, identical executable and diagnostic kernel. Inactive workers used 500 ms legacy sleeps. Empty uses 40 legacy waits without a deadline heap entry. IPC uses receive timeouts, without a payload traffic claim. Mixed uses arithmetic, clock syscall, IPC timeout, deadline and legacy. Cancel uses signal 28 and a 50 ms victim. Actual load operation counts, tick samples, counts and component distributions are in JSON. Ready plus Running counts are scheduler states sampled on BSP, including existing desktop tasks. Running is a point observation, not physical utilization.

| Phase | Overshoot P95 ms 2 / 4 | Ready to Running P95 ms 2 / 4 | Runnable P95 2 / 4 |
|---|---|---|---|
| Empty | — | — | 10 / 10 |
| Idle | 5.17 / 5.48 | 0.33 / 0.55 | 11 / 11 |
| CPU | 74.30 / 6.61 | 70.28 / 2.58 | 13 / 12 |
| Scalar | 74.63 / 6.06 | 70.25 / 1.25 | 13 / 12 |
| IPC | 5.24 / 5.41 | 0.40 / 0.76 | 11 / 12 |
| Additional deadline | 5.19 / 5.71 | 0.42 / 0.80 | 12 / 13 |
| Cancel | 5.23 / 5.61 | 0.43 / 0.90 | 12 / 13 |
| Mixed | 94.99 / 74.75 | 90.31 / 70.29 | 21 / 17 |
| Legacy | 5.23 / 5.46 | 0.46 / 0.57 | 12 / 12 |

Mixed detection P95 4.84 / 4.76 ms, phase-one lock wait 2.43 / 28.74 µs, measured hold 16.79 / 24.77 µs and handler 41.37 / 78.77 µs. The large tail tracks dispatch under runnable load. IPC-only and cancellation did not reproduce it. Quantiles are independent. Host scheduling and guest policy cannot be separated from these elapsed observations. KVM2 mixed also reached 133.89 ms in load2 and 94.51 in fixedload2, versus 15.07 historically. KVM4 load4 and fixedload4 were coarse at 75 ms. No early successful samples.

## BSP duration attribution

Dedicated irqovmf2/4, Q35 OVMF, three rounds of identical populations on TSC. Rust entry through handler exit in µs. Each cell gives n and nearest-rank median / P95 / P99 / maximum. For three events only median and maximum are informative.

| Heap or due count | KVM2 | KVM4 |
|---|---|---|
| Empty | 196 · 22.42 / 7232.02 / 10885.89 / 11243.14 | 230 · 43.95 / 10061.58 / 15843.56 / 17594.21 |
| Future only | 590 · 27.24 / 41.25 / 56.53 / 526.34 | 588 · 58.59 / 119.02 / 198.35 / 663.31 |
| 1 | 3 · 27.38 / 38.10 / 38.10 / 38.10 | 3 · 70.68 / 101.33 / 101.33 / 101.33 |
| 8 | 3 · 50.09 / 57.59 / 57.59 / 57.59 | 3 · 128.86 / 133.01 / 133.01 / 133.01 |
| 16 | 3 · 50.98 / 60.98 / 60.98 / 60.98 | 3 · 111.36 / 170.89 / 170.89 / 170.89 |
| 28 | 3 · 67.40 / 76.65 / 76.65 / 76.65 | 3 · 99.27 / 138.55 / 138.55 / 138.55 |

At 28, service medians were 33.57 / 54.49 µs, successful pops 2.10 / 2.59, placement 22.94 / 30.07, validation 3.41 / 6.34, lock acquisition 3.93 / 2.83 and notification flush 1.52 / 0.12. BIOS splitload2/4 measured a single 27 batch each at 62.58 / 81.46 µs. Empty BSP work also had millisecond tails. Host descheduling, interrupt masking and guest work cannot be separated from elapsed TSC intervals. No monotonic latency scaling or hard response bound follows.

Only the BSP writes its 512-row timer ring. No IRQ print was added. A irq holds the 18 original fields and B irq the seven additions at the same sequence. JSON ns groups and phases report n, median, P95, P99 and max. account includes pre-validation maintenance, maintenance covers timekeeping and polling, validation brackets periodic(), lock_hold ends before diagnostic task census and phase-one unlock. tick includes legacy work and service. root_trace includes root access and clearing trace cells. pop includes lookup and removal. placement includes live-owner checks, core selection, insertion or reschedule request. wake includes placement. flush includes checking the notification mask, possibly empty, and any bounded send, without measuring remote handling. tail includes census and possible phase-two lock and switch. Adjacent stamp medians at 28 were 18 / 34 ns. This does not subtract all tracing, owner lookup or census costs. Assembly save/return, pure heap lookup, standalone IPI delivery and host CPU time remain unisolated. The production loop remains bounded to 32 pops, O(log n) each, with existing core selection. Deterministic 31/32/33/63/64/65/128/512 populations required 1/1/2/2/2/3/4/16 services.

## Launch and unsuccessful attempts

04A tcg2 reached kernel, user services, VFS, desktop, Terminal visibility and focus. No foreground EXEC receipt, worker, registration or probe handshake was recorded. tcgexact2 repeated the same ISO (04A vfs.iso), probe SHA-256, two CPUs, input pacing and timeouts. It launched PID 42, admitted 1/8/16/27, then refused the last two batches at worker zero, settled 52/52 and exited 0. tcgexactordinary2 on the same image returned 60 ordinary samples. tcgreplay2 and tcgordinary2 on 04A diag.iso also succeeded. The original symptom was intermittent at the terminal-to-exec boundary. It did not recur on exact replay. The evidence cannot distinguish input delivery, focus timing and TCG execution variability. There is no evidence of a deadline or post-launch lifecycle failure in that attempt. No production or harness timeout extension.

* fault4 and freeze4 each completed 19 kills then timed out polling for simultaneous empty heap and child arrival. The child can re-register immediately, leaving no persistent empty condition. D/v1 preserves the original controller. Later probes use monotonic expiry and registration counts, retaining the same time bound. No claim to know the precise missed polling instant.
* matchload2/4 used invalid tv_nsec 2000000000 in the parking helper. Legacy nanosleep rejected it. Subsequent runs used 500000000. retryfault4 selected an absent historical fixture via the reserved re prefix before QEMU startup.
* load2/4 and fixedload2/4 retained 342/40 and 552/564 truncated single-line IRQ records. Only complete fields were decoded, missing suffix values excluded. splitload and irqovmf split the output after capture, with zero truncated records. All these runs remain in JSON.

## Acceptance and HR-05 decision

The [HR-01 roadmap](sunlight-time-hr-01.md#L222) calls for due, past and zero behavior, 1/16/maximum population, periodic phase, cancellation, kill, reuse, remote insertion and lost-wake coverage. 04 and 04A retain the immediate, rational cadence, mixed, remote CPU mask, budget and recovery evidence. This review closes the supported native range, both ownership orders, stale generation and replacement overlap. Ordinary release ordinary2 booted the desktop, ran 60 samples and exited 0. Every successful guest logged the ~100 Hz LAPIC arm. Legacy sleeps, IPC timeout and absolute waits operated together. The original quantum and accounting code are unchanged. The six quantum tests and two new boundary tests bring the rerun of 415 to 423. No unexplained correctness regression or outstanding deadline blocker. Physical platforms and exact latency guarantees remain outside the qualified scope.

HR-05 may start isolated integration. Queue::first, insert's earlier flag, remove's root flag and pending(now) expose the decisions. The current sleep path discards hints. A future backend must publish changed minima under the guard, coalesce a remote BSP rearm request and flush outside locks. Existing dispatch notifications alone do not guarantee reprogramming. Recheck minimum and generation after programming, handle stale IRQs and give overdue backlog prompt bounded continuation. Use shadow_clock's epoch and sticky failed state to invalidate conversions. Recompute from remaining intervals when changing clock domains.

BSP periodic, TSC deadline and LAPIC one-shot share the local timer LVT. Select one owner. Retain the 100 Hz logical boundaries for timekeeping::advance_global_tick, scheduler accounting and shadow_clock::periodic validation including PM sampling. Maintain phase through delays and never charge extra deadline IRQs as ticks. Keep AP timers independent. Validate TSC conversion and minimum lead, calibrate and clamp one-shot count, and retain periodic rollback on unsupported mode, missed events or failed delivery. Test halt, remote earlier insertion, cancellation, overload and recovery before activation. Independently pursue the lease audit, terminal input receipts and host scheduling correlation if finer attribution is required.

## Reproduction

D/host.py lists the retained suites. Also compile kernel/src/sched/quantum.rs and tools/time_hr04/boundaries.rs with rustc --test --edition=2021. D/queue.log is the six-test queue suite called mixed in 04A. Build sunlight-kernel --release with time_hr_smp_test for race.iso and without for ordinary.iso. D/pack.py takes the stem. D/app.py builds the HR_04A + HR_B variants including HR_GROUP, HR_IRQ and HR_MATCH. D/run.py takes the stem and fresh case names ending in CPU count under PYTHONPATH=tools. Preserve the recorded hashes, since earlier pilot binaries differ. D/build.log and build2.log correspond to b.iso and race.iso. D/ordinary.build covers ordinary. Run python3 tools/time_hr04/report04b.py against this captured matrix to validate and emit JSON. Successful runs are counted once. TCG totals, ordinary samples and failed attempts are outside the instrumented KVM balance.
