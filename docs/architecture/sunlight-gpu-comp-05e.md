# SUNLIGHT-GPU-COMP-05E — resize and restart qualification

**PARTIAL. COMP-06 BLOCKED.** Historical ACQUIRE: **UNRESOLVED / NOT_REPRODUCED**
in 05D. New natural expiries in 05E are independent evidence. No attribution
of earlier events, production change, deadline increase or persistence.

## Original evidence

See `target/comp05e/history.json` for each command cohort, full build hashes,
targets, last progress, exit, resource equations and original result. All slots
requested 05D test ISO d7b66bcb…9e84 (gpu-comp-test, 05D rings, QEMU GPU
trace, KVM, VirGL). B = SeaBIOS, O = Q35 OVMF; digit = vCPUs. C = highest
confirmed sustained checkpoint; R = logged resize commits, not mouse packets.
Handles are created/released in Display's workload. Each PASS reached S5,
collector captured and ledger balanced. QEMU uses -no-shutdown and is then
terminated by the harness. A dash means no measurement.

|Execution|C|ACQUIRE|R|Handles|Last progress / result|
|---|---:|---:|---:|---|---|
|B1-1|0|—|0|—|no serial / collector abort|
|B1-2|0|816|86|87/86|955×541 / unresolved, harness cleanup without S5|
|B2-1|2000|3619|128|131/131|S5 PASS|
|B2-2|2000|3426|123|126/126|S5 PASS|
|B4-1|0|—|0|—|no serial / collector abort|
|B4-2|2000|3333|113|116/116|S5 PASS|
|O1-1|2000|3168|117|120/120|S5 PASS|
|O1-2|2000|3158|124|127/127|S5 PASS|
|O2-1|2000|3468|149|152/152|S5 PASS|
|O2-2|2000|3358|110|113/113|S5 PASS|
|O4-1|0|—|0|—|UEFI DVD start / collector abort|
|O4-2|2000|3273|112|115/115|S5 PASS|
|B1-3 supplement B1-1|2000|3206|112|115/115|S5 PASS|
|B4-3 supplement B4-1|2000|3465|128|131/131|S5 PASS|
|O4-3 supplement O4-1|2000|3390|111|114/114|S5 PASS|

8/12 original, 3/3 supplemental. The B1 supplement does not replace B1-2.
B1-1, B4-1 and O4-1 provenance actually names --version. Their logs
contain 6,391, 6,383 and 6,336 FileExistsError lines respectively. The
Popen interceptor started a sampler which queried QEMU through that same
interceptor; recursive samplers contested exclusive CPU files. QEMU logs
show host SIGTERM from PID 647150, harness -15, no S5 or ring coverage.
Firmware progress on O4 does not establish guest health at interruption.
No evidence requiring a pipe, screenshot, guest, or ring-capacity explanation.

05D's saved runner already checks -cdrom. The 05E runner additionally
matches the binary, excludes version probes, drains before terminate, saves
collector.json, and propagates errors. tools/gpu_comp_collector.py fills
partial reads, verifies every publication sequence, defers unready records
during polling and rejects loss, incomplete final batches and short writes.
The final head is a sampled cut; later events are not claimed. The guest is
never stopped to sample. verify.py requires complete files, harness success,
all checkpoint pairs, draw counts, S5, no frame failures/expiry and clean
settlement. Host interruption is distinct from collector exception, missing
coverage and demonstrated guest failure. The run log alone is not a verdict.

## Resize and new timeout evidence

05D B1-2 checks.jsonl fixes origin (115,90), client start (116,114).
Window 2, epoch 94, generation 86 handle 87 sequence 783 committed 961×528;
generation 87 handle 88 sequence 793 committed 955×541. Derived outer
957×566, client 955×541; requested client 960×540 would need outer 962×565.
The held drag had passed 800×600. Its target (1073,651) minus observed
(1068,652) exactly matches the missing (+5,−1) pixels. See pointer.jsonl,
failure.png, serial.log, calls.json and gpu.trace in target/comp05d/bios1-2.
The gate missed geometry before a confirmed target commit; no proof the WM
ever requested that precise target. Commit follows successful candidate bind,
render, ACQUIRE, front replacement and copy. No logged allocation rejection.
Seven SHM objects versus baseline five with a window open does not prove
leakage. No exact final input acknowledgement, WM capture flag or atomic
frame/screenshot pairing. No inferred link to ACQUIRE.

05E bios1-replay used the identical image and original sustained overlap
script. It reached 960×540, 513×377 and checkpoint 2000; the second window
opened but pointer observations stalled at (760,370) en route to (798,581).
2,941 ACQUIREs, no expiry. This failed replay is separate from the matrix.

05E bios4-1: calls 3685, 7327 and 7361 (Display 20/67 → PID 38 endpoint
33 epoch 94) expired queued without dequeue. All three had FIFO withdrawal,
waiter removal and non-delivery. Relative to enqueue in ms:

|Handle/sequence|Readback end|Draw settled|Expiry|Next receive check|
|---|---:|---:|---:|---:|
|111/1493|400.742|667.170|481.550|668.195|
|112/3186|962.459|1150.178|1150.305|1217.869|
|114/103|487.042|642.151|492.285|648.138|

The service replies to RENDER then performs synchronous GPU work before
receiving ACQUIRE. Two expiries fall inside teardown, one just after the
draw but before receive. Deadline uses ticks, not the ns clock. These
intervals establish unavailability, not why each GPU step took that long.
Concurrent QEMU, controls and compilation are confounders. No conclusion
about scheduler policy, graphics hardware or historical causes.

## Resource lifetime and prospective reuse

|Resource / authoritative owner|Create → destruction and dependency|Future eligibility|
|---|---|---|
|VirGL context 1 / kernel VirtIO driver|indexed_frame CTX_CREATE → CTX_DESTROY after attachment teardown|Only with device and owner epoch, reset and loss handling|
|Color 4 / driver|sized CREATE_3D + backing → fenced readback, detach context and backing, UNREF|Invalidate on size, format, stride or generation change|
|Depth 5 / driver|sized CREATE_3D → detach and UNREF after transfer|Same dimensions and context only|
|Vertex 6 and index 7 / driver|480 and 144 byte resources → reverse detach and UNREF|Immutable data only with context, layout and content identity|
|Shader and pipeline objects / VirGL context|submitted command stream → context teardown; no separate host free observation|Context-local only, keyed by exact program and state|
|Readback DMA / kernel|page allocation → settled driver completion and copy → page release|Never recycle on ambiguous fence, timeout or failed teardown|
|Staging frame / service and Display|BIND_CUBE SHM plus mapped Display view → Drop or process cleanup and last unmap|Per owner, epoch, handle, sequence and validated extent only|
|Window front / Display|client allocation → successful replacement or window close|Keep last good generation until replacement validated; never alias staging|
|Scanout / Display and driver|desktop startup → display/device teardown|Persistent desktop reference outside service lifetime|

CANCEL changes logical state; it cannot prove device retirement. Disconnect
reaps owner slots, client death uses incarnation checks, and service death
invalidates the epoch. Display must release old views and recreate streams.
Neither process exit nor unregistration substitutes for fence completion.
Driver IDs repeat every draw: scope by device, draw ordinal and command
order. Require complete error rollback, isolation, bounded accounting,
confirmed last reference and reset invalidation before considering reuse.
No resource approved for persistence here.

## Fresh matrix and controls

05E plan.json was written before launch. Same checked 05D test ISO and
original workload (including 500 ms calls and 240 s sustained budget).
All twelve final collector cuts completed. Up to three matrix guests plus
separate controls, replay and build activity overlapped, so this is not an
isolated latency comparison. 4/12 PASS, 34,478 ACQUIREs, 26 natural ACQUIRE
expiries. Each directory has verified.json, analysis, calls, raw CPU streams,
GPU trace, checks and serial; expiry.py extracts local event windows.

|Slot|Checkpoint|ACQUIRE|ACQUIRE expiry|Result / terminal observation|
|---|---:|---:|---:|---|
|B1-1|2000|3062|0|pointer 798,581 missed|
|B1-2|0|1339|0|pointer 910,200 missed; five other expiries|
|B2-1|2000|3528|0|420×265 missed|
|B2-2|0|844|0|800×600 missed|
|B4-1|2000|3657|3|pointer 899,527 missed|
|B4-2|800|2286|20|240 s budget; five other expiries|
|O1-1|2000|3066|0|PASS|
|O1-2|2000|3188|0|PASS|
|O2-1|2000|3342|0|PASS|
|O2-2|2000|3333|0|420×265 missed|
|O4-1|2000|3328|0|PASS|
|O4-2|2000|3505|3|420×265 missed|

O4-2 generations 1448, 1460 and 1467 expired before submit completion,
during teardown and during readback respectively. The first two show
289–290 ms ns-clock deltas; compare tick deadlines separately. B4-2's
bounded events are in second-expiry.log and expiries.json. The smallest
next diagnostic is a single B4 guest with paired tick/ns and per-command
completion observations under controlled host load, starting at the slow
draw before the queued request. Do not infer common cause across runs.

Focused1 passed 960×540, odd 513×377 and 961×528, then reached 955×542
instead of 955×541. Focused2 missed login; focused3's feedback pacing
experiment missed 320×480. Neither repeated full cycles nor immediate
reopen resize qualified. The last 05D B1-2 color target was 955×541.
No demonstrated allocator or generation defect; exact input delivery and
visual observation remain open. No change to the original drag algorithm.

Host logs core/service/visual/overlap: 352 baseline plus nine integration
and six collector regressions passed. All six controls were attempted:
production 2D passed; lifecycle, production GL and BIOS legacy missed
login, OVMF legacy missed desktop switch, faults recovered at epoch 100
but missed probe 4. Separate supplements.log and rechecks.log preserve
all retries. Lifecycle later passed; fault recheck missed probe 3, production
GL rendered but missed overlap geometry, BIOS legacy failed trace count
and OVMF legacy missed active title. Production compatibility remains partial.

## Supervised restart

stress.log and stress-extra.log: restart1/2 panicked at heap mapping before
service entry. Isolated source inherited duplicate Cargo linker settings;
__kernel_end was the image base. Removing the duplicate config in the
isolated copy restored ffffffff93017f21 (build4, audit.sha256). No heap
code change. Runs 3–7 used original test media: 3/4/6/7 finished four
cycles each, 5 missed its second probe. Audit runs a1/a3/a4 completed
four each. a2 missed probe 3 after two, a5 failed transition validation
after two; serial shows a third commit but it is not counted. 33 observed
replacement motion checks across independent boots, 28 in seven complete
four-cycle runs with reopen, closure and S5. No single 20-cycle soak.
Four cycles per guest respect the supervisor restart budget after the
startup test. Probe 3 exits after a settled resize draw. Pending ACQUIRE
is confirmed retrospectively by matched FIFO drops where observed.
Never count this as killing a live fence. Idle/lifecycle isolation and
stale epoch rejection occur in the startup fixture. Separate targeted
two-window, in-flight GPU, closure and late-reply restart coverage is open.

|Boundary|restart-a1 observation / accounting|
|---|---|
|S0/S1|Registration precedes desktop baseline. Startup PID 32 epoch 82, workload PID 38 epoch 94. Five baseline SHM objects.|
|S2|Animated window 2; Display 20/67 owns front and staging view.|
|S3|Pending 338×320 generation 1 replacement; DMA and draw stages precede settled exit.|
|S4|EXIT05 lists old and candidate handles, sequence, state, owner and token; service exits.|
|S5|Process cleanup and endpoint removal events 60/61/62; matched FIFO and waiter identities, last unmap may follow registration.|
|S6|PID/epoch 42/100, 43/102, 44/104, 45/106; numeric handle 1 reused under new epochs.|
|S7|Generations 2–5 alternate 338×320 and 320×320, motion observed after each.|
|S8|Close, reopen and close; no active workload handles.|
|S9|Original SHM identities, no pending workload IPC or transient DMA, S5 shutdown.|

See retirement.json alongside unmodified raw reconciliation in each audit
directory. a1: 1,070 calls consumed; 1,066 ordinary queue and waiter
removals plus four endpoint removals each (513,609,710,805). Ten handles
minus two normal destroys and eight exit slots matched to dead service,
bind token and final release. Ten staging objects (4,194,304 bytes), ten
views each side and six fronts (2,506,752 bytes) reclaimed. SHM 5+51−51=5.
51,904 DMA pages allocated/freed, 514 contexts, backing attachments and
fence pairs, 514 of each resource 4–7 and 2,056 context attachments
balanced. a3/a4 also match eight exit slots and four dropped calls each.
The raw decoder clears logical slots on server change; only the independent
exit join supports retirement. Persistent services are represented by the
baseline, not a full capability census. Per-grant revocation, all frame
records, deferred destruction, exact front-to-generation identity and
device-internal frees are not independently verified. No claim of global
zero growth or full restart settlement. COMP-06 remains blocked.
