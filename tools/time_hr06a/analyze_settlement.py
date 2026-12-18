"""Generate the HR-06A.1 ledger from retained guest and host receipts."""
import argparse
import ast
from collections import Counter, defaultdict
import hashlib
import json
from pathlib import Path
import re

from analyze import stats


ARRAY = r"(\[[\d, ]*\])"
LEDGER = ["registered", "delivered", "timed_out", "interrupted", "disconnected",
          "terminated", "receipts_consumed", "receipts_discarded", "cancelled"]
IRQ = ["bsp_timer_irqs", "logical_ticks", "oneshot_programs", "remote_rearm_sent",
       "remote_rearm_serviced", "tsc_deadline_consumed", "tsc_deadline_stale",
       "armed_target_ns", "last_bsp_irq_ns"]


def records(text, tag, fields):
    return re.findall(r"^HR06A1 " + tag + " " + fields + "$", text, re.MULTILINE)


def numbers(*values):
    return [int(value) for value in values]


def measurements(rows, hz):
    result = {"cycles": stats(rows)}
    if hz:
        result["ns"] = stats(value * 1_000_000_000 / hz for value in rows)
    return result


def inspect(path, builds):
    result = json.loads((path / "results.json").read_text())
    text = (path / "serial.log").read_text(errors="replace") if (path / "serial.log").exists() else ""
    result["evidence"] = str(path)
    result["kernel_sha256"] = builds.get(result.get("iso_sha256"))
    result["clock_event"] = re.findall(r"\[CLOCKEVENT\] (.*)", text)
    result["vfs_settlement"] = "settlement confirmed before ACPI S5" in text
    result["guest_failures"] = re.findall(r"(?:HR06A FAIL|\[KERNEL PANIC\]).*\n[^\n]*", text)
    result["workload"] = re.findall(r"^HR06A1 start .*", text, re.MULTILINE)
    hz_match = re.search(r"^HR06A1 start .*cycles_hz=(\d+)", text, re.MULTILINE)
    hz = int(hz_match[1]) if hz_match else 0
    result["sample_cycle_hz"] = hz
    ledger = records(text, "ledger", ARRAY)
    if ledger:
        wait = dict(zip(LEDGER, ast.literal_eval(ledger[0]), strict=True))
        wait["still_pending"] = wait["registered"] - sum(wait[name] for name in LEDGER[1:6] + LEDGER[8:])
        assert wait["still_pending"] == 0
        assert wait["registered"] - wait["terminated"] == wait["receipts_consumed"] + wait["receipts_discarded"]
        result["wait_ledger"] = wait
    resources = {label: ast.literal_eval(values)
                 for label, values in records(text, "resources", r"(before|after) " + ARRAY)}
    if resources:
        result["resource_census"] = dict(
            fields=["live_tasks", "borrowers", "task_slots", "free_pages",
                    "endpoint_rows", "capability_rows", "global_fifo_depth"],
            **resources,
        )
    result["final_pending"] = [ast.literal_eval(row) for row in records(text, "settled", ARRAY)]
    receives = {int(key): (int(returned), ast.literal_eval(raw))
                for key, returned, raw in records(text, "receive", r"(\d+) (\d+) " + ARRAY)}
    extra = {int(key): ast.literal_eval(raw)
             for key, raw in records(text, "extra", r"(\d+) " + ARRAY)}
    result["timeout_samples"] = stats(returned - row[8] for returned, row in receives.values()
                                      if row[2] and row[7] == 8)
    assert result["timeout_samples"].get("min", 0) >= 0
    blocked = [(returned, row) for returned, row in receives.values() if row[2]]
    result["syscalls_per_blocked_operation"] = Counter(row[0] for _, row in blocked)
    result["runnable_transitions_per_blocked_operation"] = Counter(row[15] for _, row in blocked)
    assert all(row[15] == 1 for _, row in blocked)
    result["detachment"] = {}
    for status in [0, 8, 10, 11]:
        selected = [(returned, row) for returned, row in blocked if row[7] == status]
        result["detachment"][status] = dict(
            indexed_removal=measurements([row[10] for _, row in selected if row[10]], hz),
            parked_until_receipt_ns=stats(row[3] - row[1] for _, row in selected),
            claim_to_ready_ns=stats(row[4] - row[3] for _, row in selected),
            remove_to_ready_ns=stats(row[4] - row[11] for _, row in selected),
        )
    idle = {}
    irq = {(int(scenario), mark): ast.literal_eval(raw) for scenario, mark, raw in
           records(text, "irq", r"(\d+) (\w+) " + ARRAY)}
    for scenario, begin, end, target, root, after_root, before, after in records(
        text, "idle", r"(\d+) (\d+) (\d+) (\d+) (\d+) (\d+) " + ARRAY + " " + ARRAY
    ):
        scenario, begin, end, target, root, after_root = numbers(scenario, begin, end, target, root, after_root)
        before, after = ast.literal_eval(before), ast.literal_eval(after)
        assert scenario in (3, 4) or before == after
        row = dict(begin_ns=begin, end_ns=end, original_deadline_ns=target, root_before_ns=root,
                   root_after_ns=after_root, dispatches_before=before, dispatches_after=after)
        for start, stop in [("before", "after"), ("prior", "later")]:
            if (scenario, start) not in irq or (scenario, stop) not in irq:
                continue
            snapshots = [irq[scenario, mark] for mark in (start, stop)]
            names = IRQ + [f"ap_{index + 1}_timer_irqs" for index in range(len(snapshots[0]) - len(IRQ))]
            row[start], row[stop] = (dict(zip(names, snapshot, strict=True)) for snapshot in snapshots)
            delta = {key: row[stop][key] - row[start][key] for key in names if not key.endswith("_ns")}
            delta["global_lapic_timer_irqs"] = delta["bsp_timer_irqs"] + sum(
                value for name, value in delta.items() if name.startswith("ap_"))
            row[start + "_to_" + stop] = delta
        selected = [(key, row_) for key, (_, row_) in receives.items() if (key - 30000) // 16 == scenario]
        row["blocked_abs_receives"] = [dict(message=key, syscalls=row_[0], generation=row_[2],
                                           ownership_status=row_[7], registered_ns=row_[1], claim_ns=row_[3],
                                           ready_ns=row_[4], first_dispatch_ns=row_[5],
                                           bsp_irq_sequence=extra.get(key, [0])[0])
                                       for key, row_ in selected]
        idle[scenario] = row
    result["idle"] = idle

    pops = defaultdict(list)
    for depth, index, values in records(text, "fifo", r"(\d+) (\d+) " + ARRAY):
        row = ast.literal_eval(values)
        assert row[13] == int(depth) - int(index)
        pops[row[13]].append(row[12])
    result["fifo_pop_by_depth"] = {key: measurements(values, hz) for key, values in pops.items()}
    result["endpoint_close"] = [
        dict(initial_depth=int(depth), destroyed_queued=bool(int(released)),
             cycles=dict(zip(["removed", "fifo_and_waiter_deque_release", "capability_stage",
                              "close_waits_and_calls", "total"], ast.literal_eval(raw), strict=True)),
             cycle_hz=hz)
        for depth, released, raw in records(text, "close", r"(\d+) (\d+) " + ARRAY)
    ]
    for close in result["endpoint_close"]:
        if hz:
            close["ns"] = {field: value * 1_000_000_000 / hz
                           for field, value in close["cycles"].items() if field != "removed"}

    thread = []
    for sample, tid, coordinates, endpoint, endpoint_row, generation, heap in records(
        text, "replace", r"(\d+) (\d+) " + ARRAY + r" (\d+) (\d+) (\d+) (\d+)"
    ):
        thread.append(dict(zip(
            ["sample", "tid", "slot", "task_incarnation", "vm_generation",
             "endpoint_id", "endpoint_row", "wait_serial", "heap_at_registration"],
            numbers(sample, tid, *ast.literal_eval(coordinates), endpoint, endpoint_row, generation, heap),
            strict=True)))
    process = []
    for sample, pid, coordinates, endpoint, generation, status in records(
        text, "process", r"(\d+) (\d+) " + ARRAY + r" (\d+) (\d+) (\d+)"
    ):
        process.append(dict(zip(
            ["sample", "pid", "slot", "task_incarnation", "vm_generation",
             "endpoint_id", "wait_serial", "waitpid_status"],
            numbers(sample, pid, *ast.literal_eval(coordinates), endpoint, generation, status), strict=True)))
    for name, identities in [("threads", thread), ("processes", process)]:
        if not identities:
            continue
        assert len({row["task_incarnation"] for row in identities}) == len(identities)
        assert len({row["wait_serial"] for row in identities}) == len(identities)
        assert len({row["endpoint_id"] for row in identities}) == len(identities)
        fields = ["slot", "pid" if name == "processes" else "tid", "vm_generation"]
        if name == "threads":
            fields.append("endpoint_row")
        result[name] = dict(count=len(identities), coordinates=identities,
                            distinct={key: len({row[key] for row in identities}) for key in fields})

    send = {int(key): (int(request), ast.literal_eval(raw)) for key, request, raw in
            records(text, "send", r"(\d+) (\d+) " + ARRAY)}
    stress = {}
    for workers, target, count in records(text, "contention", r"(\d+) (\d+) (\d+)"):
        workers, target, count = numbers(workers, target, count)
        phases = defaultdict(list)
        base = 100000 + 1000 * workers
        ids = [base + sender * 100 + index for sender in range(2) for index in range(count)]
        for message in ids:
            request, sender = send[message]
            returned, receiver = receives[message]
            entry, locked, enqueue, ipc_start, ipc_end, _, sched_end = sender
            generation, _, ready, running = receiver[2:6]
            transfer = receiver[14]
            stages = [
                ("producer_target_to_first_request", target, request) if message in (base, base + 100) else None,
                ("request_to_entry", request, entry), ("scheduler_lock_wait", entry, locked),
                ("scheduler_lock_hold_lower_bound", locked, sched_end),
                ("ipc_shard_hold_lower_bound", ipc_start, ipc_end),
                ("lock_acquired_to_enqueue", locked, enqueue), ("enqueue_to_transfer", enqueue, transfer),
                ("transfer_to_user", transfer, returned), ("request_to_user", request, returned),
            ]
            if generation:
                stages += [
                    ("transfer_to_deadline_removal", transfer, receiver[11]),
                    ("deadline_removal_to_receipt", receiver[11], receiver[3]),
                    ("receipt_to_ready", receiver[3], ready),
                ]
                if running:
                    stages += [("ready_to_dispatch", ready, running), ("dispatch_to_replay", running, receiver[6])]
            for stage in filter(None, stages):
                name, start, end = stage
                assert 0 < start <= end, (message, name, start, end)
                phases[name].append(end - start)
        stress[workers] = dict(messages=2 * count, phase_ns={phase: stats(raw) for phase, raw in phases.items()})
    result["contention"] = stress

    frames = {}
    for rate, scale, calls, messages, timeouts, _ in re.findall(
        r"^HR06A loop (\d+) (\d+) (\d+) (\d+) (\d+) (\d+)$", text, re.MULTILINE
    ):
        rate, scale, calls, messages, timeouts = numbers(rate, scale, calls, messages, timeouts)
        work = [numbers(index, due, stamp, seen) for index, due, stamp, seen in re.findall(
            rf"^HR06A frame {rate} {scale} (\d+) (\d+) (\d+) (\d+)$", text, re.MULTILINE)]
        assert len(work) == 12 and all(stamp >= due for _, due, stamp, _ in work)
        epoch = work[0][1] - 1_000_000_000 * scale // rate
        assert all(due == epoch + index * 1_000_000_000 * scale // rate for index, due, _, _ in work)
        frames[f"{rate}/{scale}"] = dict(epoch_ns=epoch, ipc_receives=calls, ordinary_messages=messages,
                                         stop_messages=1, timeout_returns=timeouts, frames=len(work),
                                         frames_during_burst=sum(0 < seen < messages for _, _, _, seen in work),
                                         overshoot_ns=stats(stamp - due for _, due, stamp, _ in work))
    result["cadence"] = frames
    result["cancelled_deadline_crossings"] = [
        numbers(*row) for row in records(text, "crossing", r"(\d+)" + r" (\d+)" * 11)
    ]
    legacy = [numbers(*row) for row in records(text, "legacy", r"(\d+)" + r" (\d+)" * 7)]
    if legacy:
        assert all(absolute_end >= absolute for *_, absolute, absolute_end in legacy)
        result["legacy_repeat"] = {
            "legacy_overshoot_ns": stats(end - start - 10_000_000 for _, _, start, _, end, *_ in legacy),
            "absolute_overshoot_ns": stats(row[-1] - row[-2] for row in legacy),
            "samples": legacy,
        }
    if result["status"] == "PASS" and result["final_pending"]:
        assert result["vfs_settlement"] and result["guest_s5"]
        assert all(not any(row) for row in result["final_pending"])
        dropped = sum(row["cycles"]["removed"] for row in result["endpoint_close"])
        delivered = (sum(sample["cycles"]["n"] for sample in result["fifo_pop_by_depth"].values())
                     + sum(row["messages"] for row in result["contention"].values())
                     + sum(row["ordinary_messages"] + row["stop_messages"] for row in frames.values()))
        if not delivered:
            delivered = sum(data[7] == 0 for _, data in receives.values())
            delivered += sum(int(mode) == 30 for _, mode, _, _ in records(
                text, "outcome", r"(\d+) (\d+) (\d+) (\d+)"
            ))
        result["fixture_messages"] = dict(enqueued=delivered + dropped, delivered=delivered,
                                          released_on_destroy=dropped, remaining=0)
    return result


def main():
    def sha(path):
        with path.open("rb") as source:
            return hashlib.file_digest(source, "sha256").hexdigest()
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("evidence", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--status", choices=["PARTIAL", "PASS"], required=True)
    args = parser.parse_args()
    history = json.loads(Path("docs/architecture/sunlight-time-hr-06a-results.json").read_text())
    builds = {sha(iso): identity.read_text().strip() for identity in args.evidence.glob("*/elf.sha256")
              for iso in identity.parent.glob("*.iso")}
    runs = {manifest.parent.name: inspect(manifest.parent, builds)
            for manifest in sorted(args.evidence.glob("*/results.json"))}
    host = {}
    for entry in sorted(args.evidence.glob("host-*.log")):
        host[entry.stem] = {kind: sum(int(count) for count in
                                    re.findall(rf"(\d+) {label}", entry.read_text()))
                            for kind, label in [("passed", "passed;"), ("failed", "failed;")]}
    scheduler_test = args.evidence / "scheduler-timer.log"
    if scheduler_test.exists():
        scheduler_output = scheduler_test.read_text()
        count = re.search(r"Ran (\d+) tests?", scheduler_output)
        if count and scheduler_output.rstrip().endswith("OK"):
            host["scheduler-timer"] = {"passed": int(count[1]), "failed": 0}
    release_identity = args.evidence / "release.sha256"
    report = dict(milestone="SUNLIGHT-TIME-HR-06A.1", status=args.status,
                  updated_hr06a_status=args.status, time_hr_06b_ready=args.status == "PASS",
                  production_behavior_changed=False, evidence_root=str(args.evidence),
                  historical_host_passes=history["host_passes"],
                  historical_report="docs/architecture/sunlight-time-hr-06a-results.json",
                  historical_absolute_timeout_samples=1320,
                  historical_absolute_early_completions=0,
                  historical_legacy_minimum_overshoot_us={"automatic": -3943, "periodic": -838},
                  historical_clean_shutdowns=15,
                  historical_event_frames=624,
                  ordinary_release_build=dict(
                      sha256=release_identity.read_text().split()[0] if release_identity.exists() else None,
                      log=str(args.evidence / "release.build"),
                      boot_evidence="reuse unchanged production HR-06A release guests",
                  ),
                  newly_rerun_host_checks=host,
                  host_mixed_operations=history["host_mixed_operations"],
                  wait_ledger=dict(sum_ledgers(runs)),
                  message_ledger=dict(sum_messages(runs)),
                  outstanding_correctness_gates=[
                      "Complete qualified SMP replacement settlement and resolve the KVM4 call timeout.",
                      "Complete same-task cancelled-deadline crossings and focused cadence replay.",
                  ] if args.status == "PARTIAL" else [],
                  measurement_limits=[
                      "No matched four-worker stage attribution on both timer backends.",
                      "Global excess timer arrivals lack per-deadline hardware causality.",
                      "The separate legacy phase workload did not execute.",
                  ],
                  independent_recommendation="SUNLIGHT-SCHED-PERF-01",
                  native_passes=sum(run["status"] == "PASS" for run in runs.values()),
                  native_attempts=runs)
    args.out.write_text(json.dumps(report, indent=2) + "\n")


def sum_ledgers(runs):
    totals = Counter()
    for run in runs.values():
        if run["status"] == "PASS":
            totals.update(run.get("wait_ledger", {}))
    return totals


def sum_messages(runs):
    totals = Counter()
    for run in runs.values():
        if run["status"] == "PASS":
            totals.update(run.get("fixture_messages", {}))
    return totals


if __name__ == "__main__":
    main()
