# Round Robin slice policy

Ordinary IPC wakeups mark the receiver ready, enqueue it, and request
rescheduling. The wake-priority selector can bypass FIFO when the current
task is still running and the ready receiver has a lower nice value. When the
sender blocks, normal FIFO dispatch chooses the next task. A direct message
delivery to a waiting receiver does not transfer CPU ownership.

## EMA and carry floor

Measure execution across all fragments of a turn and update the RR EMA once on
retirement. Use a fixed-point score from 0 to 1024, with a quarter weight on
the newest sample and a sample clamp of two ticks. Map that entire score range
linearly to 1–8 ticks, rounding down to a whole tick. Remove the RR nice slice
bias and promotion bonus so the mapping and upper bound stay consistent.
Preserve the legacy BORE policy. Keep residual credit at 1 ms or more with
calibrated timing, or one callback tick or more in fallback. A smaller
remainder retires the turn and feeds the EMA.

Burst score readers are the legacy BORE tier classifier and quantum policy,
the RR slice mapping, the nice-counter burst multiplier, the legacy burst
adjustments and EMA recurrence, process creation and burst-average diagnostics,
the IPC PTY stall trace, and the scheduler benchmark's burst traces and
budget reporting.

## Skip aging and wake priority

The old RR picker skips a positive-nice task when its counter, after charging
the visit, is at most −3 and its last run was at most 100 ticks ago. The charge
is `(nice / 4 + 1) * factor`, with factor two above burst score 768 and one
otherwise. At larger charges, the one-point recovery on skip can keep a task
in debt until age rescue. Scale the skip threshold with nice, recover more
than one visit's charge on a skip, and retain the elapsed-wait rescue. A
positive-nice task can be admitted at any level.

After four consecutive wake-priority bypasses, let the current turn finish and
require a FIFO dispatch. The cap alone can add one nominal maximum slice per
affected hop, or 240 ms across input → compositor → terminal → pty at 100 Hz
with the 8-tick ceiling. This is a conservative bound on the cap's contribution
under one forced admission per hop. It excludes ordinary FIFO backlog,
timer delivery delay, IPC work, and kernel execution that cannot be preempted.
Four bypasses allow all three hops of this chain when the streak starts empty.

## Carry placement

Enable the opt-in Cargo feature `rr_carry_tail` to append carried tasks to
the FIFO. The default retains front placement. On one CPU with N continuously
runnable FIFO hogs already ahead, the tail task waits up to N maximum slices
plus the wake task's remaining slice. That is nominally 80N + 80 ms before
timer and dispatch overhead. With additional priority wakes, up to four
bypass dispatches can intervene between FIFO admissions, giving a
conservative budget bound of `5(N + 1) × S_max` including the initial wake
task. Both bounds assume local eligibility and FIFO hogs that remain runnable.
Timer delivery, pinned or ineligible contexts, and time spent outside
preemptible execution can extend observed wall-clock wait.
