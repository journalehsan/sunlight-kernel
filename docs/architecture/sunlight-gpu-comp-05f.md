# SUNLIGHT-GPU-COMP-05F — Natural ACQUIRE expiry

**PARTIAL. COMP-06 blocked.** All 26 queued timeouts followed the **same
surface and sequence's own RENDER**. No unrelated frame was ahead of them.
The single service cannot receive during the draw, but even an immediate
dequeue cannot make these frames ready. Six expired before confirmed
readback, ten during teardown and ten after successful copy/release but
before receive. The last ten include delivery of overdue timers: the
expiry interrupt is not the instant the budget ran out.

The strongest common signal is host scheduling delay, across several
different guest operations. The historical data cannot assign an individual
slow command to hardware, VirGL, or the host scheduler. There is no evidence
that removing one operation fixes this. No production change or deadline
change. 05B's seven, 05C's controlled stalls and 05D's zero in 37,680 are
separate cohorts. 05E had 26 in 34,478 across twelve completed collections.

## Reconstruction

See target/comp05f/summary.json → expiries. Each contains the original
call (enqueue ns, absolute deadline and expiry ticks, endpoint, epoch,
caller/incarnation, server, handle, sequence and disposition), previous
RENDER, GPU ordinal and marks, disjoint clipped budget_ns, dispatch
coverage, host cuts, matching successes and next committed replacement.
history.py merges CPU streams by guest ns, checks the preceding pop, joins
cube blocks by ordinal and extent and verifies fence response, four unrefs
and successful settlement. Trace is untimestamped on the QEMU side.
Incomplete final draws in B4-2/O4-2 are not completed samples.
Serial ACQ05A identifies candidates; where absent B4-2 has one window at
generation 106 throughout this interval. A new handle absent from commits
is inferred to be a replacement. An uncommitted candidate has no independent
committed generation. All 26 were withdrawn, waiter removed, not popped
or delivered. All eventually have a later commit, not a late success.

26 distinct receive exclusions; **21 recovery episodes** grouping by run,
window and next committed handle. B4-2 sequences 1115–16, 1233–34,
1368–70 and O4-2 606–07 share recoveries. Each has intervening service
progress; independent underlying host congestion episodes cannot be
counted from these samples. B4-1 7327 and 7361 occur during two-window
work; O4-2's three during the resize sweep; the rest at steady 513×377
including reconnects. No initial open, retirement or reopen ACQUIRE
failure. The dominant budget segment was setup 13, readback 9, teardown 4.
Asterisk denotes candidate. Before = RENDER pop to enqueue; queued =
enqueue to observed expiry; to receive starts at enqueue. All four vCPUs.

|Run / call|Window / front / handle / sequence|Extent|Enqueue → expiry|Before / queued / to receive (ms)|Largest queued segment|Next commit h/s|
|---|---|---|---|---|---|---|
|bios4-1 / 3685|2/110/111/1493|513x377|setup → teardown|36.99 / 481.55 / 668.20|readback|112/1494|
|bios4-1 / 7327|2/110/112/3186|513x377|setup → return|37.88 / 1150.30 / 1217.87|readback|115/3187|
|bios4-1 / 7361|3/2/114/103|344x296|setup → teardown|46.06 / 492.28 / 648.14|setup|116/104|
|bios4-2 / 2774|2/106/107/1053|513x377|setup → return|30.84 / 501.42 / 502.29|readback|108/1054|
|bios4-2 / 2819|2/106/108/1071|513x377|backing_allocate → teardown|0.31 / 503.97 / 517.21|readback|109/1072|
|bios4-2 / 2830|2/106/109/1073|513x377|setup → teardown|21.95 / 467.45 / 469.37|setup|110/1074|
|bios4-2 / 2881|2/106/110/1094|513x377|backing_allocate → return|1.42 / 1180.77 / 1201.61|setup|111/1095|
|bios4-2 / 2912|2/106/111/1105|513x377|setup → teardown|8.30 / 496.65 / 687.55|setup|112/1106|
|bios4-2 / 2940|2/106/112/1115|513x377|reply_to_entry → return|57.09 / 671.50 / 674.95|setup|114/1117|
|bios4-2 / 2949|2/106/113*/1116|513x377|backing_allocate → return|38.80 / 1294.38 / 1355.15|readback|114/1117|
|bios4-2 / 3023|2/106/114/1146|513x377|setup → return|276.18 / 794.13 / 812.08|setup|115/1147|
|bios4-2 / 3148|2/106/115/1197|513x377|setup → teardown|22.44 / 503.74 / 701.73|readback|116/1198|
|bios4-2 / 3227|2/106/116/1230|513x377|readback → return|73.41 / 446.18 / 551.56|teardown|117/1231|
|bios4-2 / 3240|2/106/117/1233|513x377|setup → return|0.95 / 713.78 / 824.12|readback|119/1235|
|bios4-2 / 3247|2/106/118*/1234|513x377|setup → return|8.66 / 1033.85 / 1037.25|teardown|119/1235|
|bios4-2 / 3462|2/106/119/1334|513x377|setup → readback|16.45 / 577.44 / 682.97|setup|120/1335|
|bios4-2 / 3494|2/106/121/1343|513x377|teardown → return|463.51 / 87.68 / 102.27|teardown|122/1344|
|bios4-2 / 3522|2/106/122/1352|513x377|setup → teardown|253.13 / 701.87 / 905.03|readback|123/1353|
|bios4-2 / 3562|2/106/123/1368|513x377|setup → readback|1.63 / 520.76 / 1558.31|setup|126/1371|
|bios4-2 / 3569|2/106/124*/1369|513x377|backing_allocate → setup|0.51 / 491.98 / 1597.69|setup|126/1371|
|bios4-2 / 3578|2/106/125*/1370|513x377|setup → teardown|10.82 / 495.26 / 1987.10|teardown|126/1371|
|bios4-2 / 3630|2/106/127/1388|513x377|backing_allocate → teardown|0.90 / 507.62 / 587.89|setup|128/1389|
|bios4-2 / 3666|2/106/128/1399|513x377|setup → readback|3.89 / 527.54 / 691.64|readback|129/1400|
|ovmf4-2 / 1448|2/37/38/604|344x480|setup → setup|7.80 / 289.18 / 1181.54|setup|39/605|
|ovmf4-2 / 1460|2/38/39/606|368x480|setup → teardown|1.83 / 290.24 / 517.48|setup|41/608|
|ovmf4-2 / 1467|2/38/40*/607|392x480|reply_to_entry → readback|0.25 / 510.87 / 1113.37|setup|41/608|

## Isolated command costs

Per-frame ms, nearest rank; last column is p99 as percent of nominal 500 ms. Counts include all 3,208 matched draws. Repeated opcodes summed per draw. Totals include notify and poll; do not add these again.

|Operation|Median|p95|p99|Max|%|
|---|---:|---:|---:|---:|---:|
|acquire_reply_to_consume|0.11292|0.28196|0.65371|36.44875|0.1307|
|adjacent_marks|0.00121|0.00173|0.00209|0.00913|0.0004|
|backing_allocate|0.07070|0.13470|0.16808|2.43002|0.0336|
|backing_attach_notify|0.02383|0.17395|0.27931|4.50663|0.0559|
|backing_attach_poll|0.02169|0.15237|0.19233|1.96559|0.0385|
|backing_attach_total|0.04801|0.25986|0.40800|4.53712|0.0816|
|backing_detach_notify|0.00896|0.02558|0.05818|0.28839|0.0116|
|backing_detach_poll|0.00995|0.07595|0.10486|0.20981|0.0210|
|backing_detach_total|0.02087|0.09565|0.13839|0.30450|0.0277|
|backing_initialize|0.05079|0.09878|0.17808|0.30441|0.0356|
|backing_release|0.01693|0.03491|0.06278|2.26721|0.0126|
|command_submit|1.00738|1.46873|1.84647|3.99747|0.3693|
|command_submit_notify|0.00898|0.02600|0.05135|1.35363|0.0103|
|command_submit_poll|0.99194|1.44510|1.81092|3.96824|0.3622|
|command_submit_total|1.00522|1.46467|1.84129|3.99310|0.3683|
|context_attach_notify|0.06380|0.22303|0.40933|3.28412|0.0819|
|context_attach_poll|0.05969|0.29636|0.41197|2.38582|0.0824|
|context_attach_total|0.12529|0.44422|0.66781|3.35198|0.1336|
|context_create_notify|0.02752|0.05035|0.69266|3.32529|0.1385|
|context_create_poll|0.79002|1.10192|2.49930|5.11024|0.4999|
|context_create_total|0.82100|1.16846|2.63884|5.16078|0.5278|
|context_destroy_notify|0.00891|0.02507|0.03460|0.25645|0.0069|
|context_destroy_poll|0.70437|1.01171|1.22224|3.46733|0.2444|
|context_destroy_total|0.71756|1.02277|1.23228|3.47952|0.2465|
|context_detach_notify|0.06842|0.23501|0.42836|3.08242|0.0857|
|context_detach_poll|0.06213|0.28023|0.40286|1.75078|0.0806|
|context_detach_total|0.13472|0.46410|0.66405|3.24131|0.1328|
|draw|7.46037|10.62227|12.78433|18.50147|2.5569|
|entry_cpu_run|11.12860|24.65945|31.69816|60.50815|6.3396|
|entry_cpu_wait|0.00000|0.06396|0.35669|5.19351|0.0713|
|host_window|23.89731|31.95986|49.44671|65.94953|9.8893|
|lock|0.00160|0.00223|0.00269|0.15095|0.0005|
|main_run|6.58636|10.59347|14.30197|27.04496|2.8604|
|main_wait|0.00590|0.10176|0.86989|3.76410|0.1740|
|pixel_copy_unlock|0.07493|0.15194|0.25482|0.97458|0.0510|
|queue|7.01630|10.43205|12.58773|24.34113|2.5175|
|readback|3.48239|4.88495|6.19233|10.22712|1.2385|
|readback_notify|0.02363|0.18825|0.65400|3.21512|0.1308|
|readback_poll|3.43991|4.72595|5.91808|10.04330|1.1836|
|readback_total|3.47881|4.87757|6.18692|10.22139|1.2374|
|render_reply|0.10979|9.05675|15.41975|61.59339|3.0839|
|reply_to_entry|0.04490|0.09062|0.12994|0.28428|0.0260|
|resource_create_notify|0.09656|0.37111|1.15467|5.03169|0.2309|
|resource_create_poll|0.33969|0.62781|0.81420|2.78322|0.1628|
|resource_create_total|0.46627|0.91241|1.76665|5.41915|0.3533|
|resource_unref_notify|0.04491|0.13969|0.27165|4.28460|0.0543|
|resource_unref_poll|0.05060|0.25581|0.36039|1.33814|0.0721|
|resource_unref_total|0.10159|0.35841|0.54097|4.41535|0.1082|
|return|0.07379|0.27608|0.49847|17.98757|0.0997|
|setup|1.58348|2.77113|4.11879|7.49152|0.8238|
|teardown|1.05730|1.78984|2.43311|5.84750|0.4866|
|unavailable|7.71066|11.07575|13.24350|24.65219|2.6487|
|validate_encode|0.01393|0.03100|0.04855|0.13953|0.0097|

## What runs and when

1. Ring 3 Display (services/sunlight-display/src/cube.rs, Stream and
   Demo::render) creates and queries a handle and binds a mapped staging
   frame on open/replacement. It writes the matrix, calls RENDER
   synchronously and then ACQUIRE. The latter has its own 500 ms timeout,
   50 global 100 Hz ticks, armed once. The FIFO does not reset it.
   Successful publication must beat expiry, including validation and IPC
   after receive. There is no reserved render slice. Ticks can catch up:
   B4-2 3494 had just 88 ms wall between insertion and expiry; 2949
   had 1,294 ms. Neither interval defines a new timeout.
2. services/sunlight-gpu-comp/src/main.rs receives with a 250 ms idle
   timeout, resolves incarnation, dispatches and replies. lib.rs checks
   epoch, owner, handle, state and increasing sequence. Only after a sent
   acceptance does render change Submitted to InFlight, read the matrix
   and borrow the bound pixels exclusively. No IPC lock spans the draw.
   The calling Display loop is also serialized across windows.
3. ipc/src/gpu_3d/cube.rs draw_sized validates layout and uses GpuGetInfo
   FRAME. kernel/src/arch/x86_64/syscall.rs gpu_indexed_frame copies 64
   bytes, encodes a fixed stack packet (512 words; inline shader, vertices,
   indices, state and draw), allocates contiguous pages under PMM, zeroes
   width × height × 4 bytes, then locks GPU_DEVICE. No separate shader
   compilation or vertex upload call is visible to the guest.
4. sunlight-virtio/src/gpu/probe.rs indexed_frame creates context 1,
   creates color 4, depth 5, vertex 6 (480 bytes), index 7 (144 bytes),
   attaches backing only to color and each resource to the context.
   SUBMIT_3D then fenced TRANSFER_FROM_HOST_3D. Reverse context detach
   and unref, detaching color backing before its unref, then context
   destroy. 22 serial commands. gpu.rs ctrl2 submits two descriptors,
   notifies and spin-polls used index (10 million iteration bound, no
   wall guarantee). One command at a time; used response validation,
   including fence 1, precedes reuse of the shared command page.
5. Device lock drops, successful DMA bytes copy to user staging without
   conversion, PMM frees settled pages under lock. Ambiguous DMA is
   withheld; timeout retires the device. The service records Completed
   or Cancelled, then returns to receive. ACQUIRE checks Completed and
   exact sequence before FRAME_READY. Display validates, replaces front
   storage if needed, copies the full staging pixels, retires the previous
   stream and presents via normal desktop composition. SHM Drop is distinct
   from physical last unmap. No separate Display-copy timestamp exists in
   this trace. Reply-to-consumption includes client scheduling.

## Timing interpretation and scaling

05E marks 30/37/38/39/31/32/33/34/35/40/36/4 partition syscall entry,
allocation, zero, lock, setup, submit, transfer, teardown, unlock/copy,
release and return. The historical median / maximum draw was 693.56 /
1597.37 ms on expiries. Setup, readback, teardown and return individually
crossed 500 ms in different draws. Longest RENDER pop to receive 1997.923
ms versus 1956.951 on successes; enqueue can occur late. See history.json
for n, median, p95, p99, maximum and percentages for 26 and 9,422 delivered
comparators in these three runs. Only budget_ns is additive. A stage at
expiry is the last observed boundary, not proof a device was still busy.

The guest scheduler often counted the compositor selected throughout the
queue interval (3227 has an 87.69 ms gap). This includes interrupts and
host preemption. For each draw, bracket first/last event independently by
CPU ring head in host.jsonl; subtract /proc task schedstat at enclosing
samples. Entry vCPU runnable delay was at least 59% of the sampled window
by counter ratio in every expiry. This is a correlation, not a hard lower
bound inside the request: counters can charge earlier waits on resumption,
sampling straddles boundaries, and 3227 and 3630 changed CPUs. B4-2
expired median entry vCPU wait 621 ms vs 0.226 ms on same-size successes;
QEMU main thread 481 vs 0.701 ms. Concurrent waits overlap. No additive
host/guest decomposition or exact guest instruction time is available.

05F isolated SeaBIOS 4, same sustained workload. Copied 05E audit source,
built with cargo build --locked -p sunlight-kernel --features gpu-comp-test
in target/comp05f/source; test.sha256, run.py, bios4-1 and compare.py
preserve execution. Test-only request path inlines ctrl2's submit2/poll
and adds ring marks 70/71/72 (opcode, wire bytes, argument/status).
73 calibrates adjacent marks. TSC-derived integer ns, not ns accuracy;
median adjacent 1.214 µs, 67 extra records/draw (4,288 bytes), roughly
81 µs at that spacing, not a paired overhead measurement. No per-frame
printing added. Notify includes preparation and MMIO, poll includes host
execution gaps; readback poll is the fence wait, not a second cost.
JSONL contains absolute command boundaries, IPC interval and frame key.
No historical command subdivision inferred from this different execution.

|Size|n|Draw median / p95 ms|Readback median|Unlock + copy median|
|---|---:|---:|---:|---:|
|160×120|38|9.136 / 11.284|4.287|0.021|
|320×320|369|7.031 / 9.944|3.113|0.047|
|480×320|29|7.046 / 8.298|3.460|0.063|
|640×480|27|7.788 / 10.684|3.527|0.139|
|800×600|24|7.844 / 11.263|3.561|0.185|
|960×540|24|10.235 / 15.421|4.677|0.269|
|513×377|2263|7.513 / 10.664|3.534|0.079|

Copy scales with area; total time does not scale proportionally. Fenced
readback is the largest isolated median stage. Setup/teardown recur every
frame; frequency never varied independently. windows.json separates 2,831
before secondary, 142 primary and 141 secondary during overlap, 31 restored,
63 reopened. Not a two-window factorial at every extent. No reason to pull
persistent resources forward from COMP-06.

## Progress decision and COMP-05G

Unrelated requests would also wait, including CANCEL and DISCONNECT.
This is architectural head-of-line blocking, but none of the 26 proves
unrelated work caused its timeout. A receive before render could strand
an accepted RENDER if ACQUIRE never arrives. Returning an error on early
receipt or delaying RENDER acknowledgement merely moves the failure.
No safe service callback exists inside the locked syscall.

|Option|Compatibility, cost and failure boundary|
|---|---|
|Cooperative batches|Low Ring 3 cost between calls; cannot interrupt the 22 commands. Bound messages per turn.|
|Event completion|New kernel notification and persistent transaction state; avoid lost wakes and invalidate on reset.|
|Nonblocking fence|Needs an owned command page, pinned DMA and generation-scoped device ticket; polling only readback leaves setup and teardown exposed.|
|Deferred reply|Existing ipc_defer_reply, ipc_deferred_reply_is_live and ipc_complete_deferred_reply support bounded server-local tokens. Reject overflow explicitly; completion must still beat the original deadline.|
|Backpressure|Cheap at admission, no relief for accepted work. Keep eight surfaces per owner, 32 global.|
|Per-surface pending|One record per admitted surface, round robin; cancel only logical delivery, drop stale epochs, drain old DMA independently. Display still serializes calls.|
|Remove sync work|No demonstrated redundant barrier. Early release risks reuse before fence or teardown.|
|Persistent reuse|Higher retained memory, isolation and restart cost. No demonstrated necessity.|

First capture synchronized host switch-in/out and QEMU command timestamps
under matched contention with the same diagnostic image. If bounded
service progress is required, split only the privileged driver transaction
into start/advance/retire with one device owner and a bounded reset path.
Never retain a user pointer or spinlock across calls. Ring 3 schedules
at least one advance per bounded receive batch, validates owner, epoch,
handle, sequence and mapping before copy and exactly-once completion.
On death orphan the ticket to driver retirement, never a new server.
Require native outstanding-fence cancellation, disconnect, fairness,
old-generation and restart tests before enabling this. This design does
not guarantee progress while host threads are unscheduled.

## Independent gates

restart.json rechecks 05E audit a1–a5 without rerunning 33 recoveries.
a1/a3/a4 each match four endpoint removals to dropped FIFO/waiter pairs
in the correct call lifetime, eight exit slots plus two normal destroys,
and baseline SHM. 514/481/516 balanced cube contexts respectively, four
resources per context, backing and DMA balanced. a2/a5 end without S5,
one outstanding logical handle and seven vs five SHM objects each;
a2 also has one open context. These are interrupted cuts, not leak proof.
The ledger cannot pair each front to generation, enumerate revoked
grants or deferred device frees, or prove old-instance retirement during
live GPU work. Require instance-tagged grant, front, ticket and final
free events plus replacement baseline census. Exact settlement open.

05E B2-2 target (915,712) observed (914,712), committed 799×600;
O4-2 (899,526) observed (898,526), committed 419×265; B2-1 error
(−32,−38) matches 388×227. These support relative targeting errors,
not incorrect client translation. O2-2 alternates 264/266 high with
last pointer y=522 vs 526: observations are not atomic. B1-1/B1-2/B4-1
failed move before exact location confirmation. B1-2 ended at 916,202
vs 910,200. Relative corrections based on RFB can chase stale frames.
Need packet, guest cursor, geometry and screenshot frame IDs to distinguish
delivery, responsiveness and observation. No ACQUIRE attribution.

Host logs core/service/visual/collector: 367 existing plus two new passing
service tests for exact readiness, independent surfaces, cancellation,
busy resize, stale epoch and owner capacity recovery. They exercise state
predicates, not concurrent DMA. Native diagnostic PASS: 2,000 checkpoints,
3,208 ACQUIREs, zero expiries or ring holes, dynamic resize, overlap,
restoration, close/reopen and S5. No production fix justified; five post-fix
runs, fresh fault/restart tests and full matrix NOT RUN. This isolated
pass is not a correction or a superseding qualification.

