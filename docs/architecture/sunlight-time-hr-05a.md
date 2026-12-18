# SUNLIGHT-TIME-HR-05A — isolated BSP LAPIC one-shot

2026-12-18. **PASS for admitted KVM configurations.** HR-05B ready for isolated design. Default release remains periodic. No TSC deadline activation. [Distributions and identities](sunlight-time-hr-05a-results.json). D = target/time-hr-05a. Release 0.3.10566-alpha.3, db9f02fb00c9f5a8be29ecf311a8b506a6306848 plus existing working tree; the JSON records actual ELF, ISO, probe and serial hashes and QEMU arguments. HR-04B's 3843/3306/537 and 423 tests remain historical.

## Hardware and ownership

X = kernel/src/arch/x86_64. Intel 64 and IA-32 SDM Vol 3A, “APIC”, “Local Vector Table” and “APIC Timer” (divide configuration, initial/current count and timer modes). X/cpu_identity.rs rejects x2APIC. X/lapic.rs:66 maps MADT or IA32_APIC_BASE via HHDM; volatile 32-bit MMIO, SVR enabled. X/interrupts.rs:159 installs 0x20 and F3 before PIC IRQ0 masking. X/lapic.rs:302 masks the LVT, writes max initial count and measures one ~10 ms PIT-calibrated TSC window using current count at 0x390. DCR 0x3e0 = 3 divides by 16. Single-window calibration includes MMIO, virtualization delay and reference error; no independent accuracy bound. Existing 62500-count fallback and TSC-based calibration loop unchanged. APs arm the shared periodic count locally in X/smp.rs. Ring 0 retains the device; no change of service ownership.

event1: 62,577,100 counts/s divided, inferred input 1,001,233,600 Hz, reload 625771, TSC 2,496,137,638 Hz. baseevent1: 62,554,500 and 625545. Hardware range 1..4294967295 (~15.98 ns to 68.64 s nominal); actual minimum request 50 µs (3129 counts). X/clock_event/plan.rs uses checked boundary/addition, saturating subtraction, wide ceiling product, nonzero u32 clamp. Quantization adds <1 count above the floor before saturation. Long waits revisit every logical boundary. No subtraction of estimated program cost. All targets recomputed from absolute time.

## State machine and races

kernel/Cargo.toml:732 time_hr_oneshot is opt-in. X/clock_event/owner.rs starts periodic. Only a live BSP timer callback with qualified HR source, calibrated TSC, matching reload/rate, valid DCR and running periodic LVT may activate. With IF clear, write LVT 0x320 vector 32 mode 00 then nonzero initial 0x380; replacements write only initial. STOP is terminal. Failed qualification at boot stays periodic. Failed plan, retirement or diagnostic stop restores DCR, LVT bit 17 and saved reload on BSP service. No disarm gap via zero count. No independent missing-interrupt watchdog: loss of the sole LAPIC event may halt progress.

X/interrupts.rs:1165 sends early EOI, preserves the existing interrupt frame and IF return path. Compare legacy now_ns against (global_ticks+1)*10 ms. Convert remaining maintenance time into the qualified domain, cap at 10 ms and take the earlier heap root. Early interrupts close idle accounting, run only bounded absolute expiration, rearm and honor existing reschedule requests. Normal boundaries retain thermal sampling, validation, global time/UTC and RTC checkpoint, keyboard polling, Linux signal boundary, IPC/poll/futex timeouts, sleep expiry, reaping, elapsed slice/nice accounting, watchdog, telemetry, timer_server sequence, tty cadence and dispatch. Delayed delivery advances global time by elapsed ticks, charges elapsed slice time and executes maintenance once, without replaying missed callbacks. APs remain periodic.

Independent PM reads on BSP arrivals check for a stalled legacy boundary: after 42955 PM counts (~12 ms) without a due boundary restore periodic and validate. Ordinary maintenance always invokes HR-02C validation even with an empty queue. Frozen or displaced qualified samples retire to PM; an in-flight old count can cause an extra callback but cannot authorize success. The old absolute deadline survives. Assumes truthful PM reads within one 24-bit wrap (~4.687 s), functioning interrupts and recurring BSP execution. No simultaneous-failure, suspend, migration or physical hardware claim.

kernel/src/sched/sleep.rs:94 inserts, publishes identity and blocks under SCHEDULER. BSP holds that same guard across minimum, conversion, MMIO and target publication. A remote earlier root below the armed target sets PENDING under the guard. X/syscall.rs drops the lock before bounded F3 delivery with IF clear. X/interrupts.rs:1113 consumes pending under the guard; a timer service can win first. Multiple sends may merge; concurrent later mutations see the published target. Busy exhaustion retains pending and the already armed maintenance event; no precision guarantee on failed ICR. Cancellation leaves the earlier harmless countdown. Every stale, duplicate or superseded delivery rechecks the actual queue and 194 time, owner and pending generation. A due remainder after 32 pops selects the minimum delay; no inline retry. 512 simultaneous entries require 16 batches. Native peak eight in the new timing probe; larger populations exercised synthetically, without changing admission.

## Matched measurements

PC BIOS KVM1, 2 GiB, host,migratable=off,+invtsc. Same Ring 3 binary. Idle medians in µs; 100 per duration below 10 ms, ten otherwise. IRQ is the first instrumented BSP arrival sample after EOI and CPU lookup minus selected target, including software and virtualization latency. Periodic target estimated from current count at previous service. Detection and return are relative to requested deadline. Ready is the existing pre-enqueue timestamp; dispatch is first scheduler selection. These are proxies, not physical pin or first-instruction measurements.

| Request µs | Periodic detect | One-shot IRQ | One-shot detect | Ready to dispatch | Periodic return | One-shot return |
|---:|---:|---:|---:|---:|---:|---:|
|100|9472|3.7|6.2|123|9909|138|
|250|9335|5.6|9.2|98|9721|115|
|500|9081|12.0|14.6|124|9509|149|
|1000|8583|9.8|13.1|81|8970|108|
|2000|7577|8.1|11.0|98|7986|121|
|5000|4567|10.7|13.8|96|4988|121|
|10000|9564|7.3|10.2|78|9945|99|
|16667|2994|13.2|15.8|121|3308|150|
|33333|6305|17.5|22.0|134|6724|166|
|41667|8041|15.8|18.6|79|8496|114|
|100000|9623|14.2|19.8|125|10028|145|

Median programming bracket ~0.92 µs. Idle 1 ms detection P95/P99 26.8/35.2 µs but return P99 8.18 ms. With one arithmetic worker alternating with syscall 159, 100/500/1000 µs median detection 15.9/9.2/10.2 µs and return 167/144/122 µs; 1 ms return P99 8.81 ms. JSON keys 0_us idle, 1_us loaded; nearest-rank tails (P99 for ten samples is maximum), midpoint median. Raw E wait: load, µs, index, [start,target,registration,detection,Ready,dispatch,return,selected,count,program cycles,arrival]. No filtering. These are single matched boots under variable host load.

| Phase | Periodic IRQ / logical | One-shot IRQ / logical | Extra | Mean one-shot IRQ body µs |
|---|---:|---:|---:|---:|
|Idle legacy sleep ~1.5 s|150/150|150/150|0|23.1|
|500 µs ~1 s|100/100|1596/100|1496|7.0|
|1 ms ~1 s|101/101|947/100|847|7.9|
|16667 µs ~1 s|101/101|160/101|59|18.0|

Each logical callback executes validation and one slice timer call; uptime deltas matched logical counts in these windows. Windows stop after reaching duration and can overrun by one wait. Body includes instrumentation, lock and dispatch work, excludes assembly. Sleep, IPC timeout, eight simultaneous sleepers and process exit exercised. No independent per-task CPU share or nice fairness measurement.

## Rational timing

120 absolute intervals per rate, integer floor from one epoch. Final phase error (ms), periodic → one-shot: 24: 2.574 → .230; 25: 3.283 → .278; 30: 9.506 → .196; 60: 3.543 → .109; 24000/1001: 10.048 → .133; 30000/1001: 7.256 → .143. Two expired intervals at periodic 60, none elsewhere. JSON media includes expected and measured duration, intervals and lateness. Final phase error includes scheduling, not a frequency estimate.

## Qualification and reproduction

17 fresh guests completed desktop, foreground launch and exit 0. ordinary1 disabled, leanordinary2 feature alone, baseevent1 instrumented periodic. event1, quick2, soloquick4 and ovmfquick2 demonstrated one-shot and explicit periodic restoration with continuing IRQs and frozen arm count. PC2/PC4/Q35 OVMF2 sent 580/729/891 requests and handled 536/699/828 pending notifications with zero busy exhaustions. quick4, quick8, maskedquick2 and tcgquick2 selected coarse; no one-shot credit. freeze2 and solofreeze2 also selected coarse. freezetrial1 and freshfreeze4 froze, fault4 jumped; all three qualified then degraded during pending waits with cancellation. group2 exercised group termination. Recovery probes check source and progress, not per-transition MMIO readback.

7150 indexed timing rows, zero missing/duplicate IDs or early results. Across guests exporting ownership: 19877 registrations = 19737 expirations + 140 cancellations, zero outstanding/live. 427 host passes: previous 423 plus conversion, continuation, 120000 mixed operations and real owner with simulated device. See D/host.py, extra.py and rustc --edition=2021 --test -O tools/time_hr05a/device.rs. Full native 512 population, KVM8 high-resolution admission, per-task fairness, independent watchdog and hard latency bounds remain unqualified.

D/build.py takes fresh stem and comma-separated features or dash, then optional case names. D/pack.py uses the existing Limine tree. D/app.py builds tools/time_hr04 with HR_EVENT=1 and optionally HR_SHORT=1; use fresh output names when replaying. D/run.py uses PYTHONPATH=tools and fresh FAT disks. Recovery and ordinary probes reuse HR-04B fixtures by hash. tools/time_hr05a/report.py checks this retained matrix and emits D/report.json. No default promotion or TSC deadline programming.
