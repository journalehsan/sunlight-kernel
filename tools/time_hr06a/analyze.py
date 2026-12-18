"""Reconcile HR-06A receipts and generate the published results ledger."""
import argparse
import ast
from collections import Counter
import json
import math
from pathlib import Path
import re
import statistics


DEADLINES_US = [100, 250, 500, 1000, 2000, 5000, 10000, 16667, 33333, 41667, 100000]


def stats(values):
    ordered = sorted(values)
    if not ordered:
        return {"n": 0}
    return {
        "n": len(ordered), "min": ordered[0], "median": statistics.median(ordered),
        "p95": ordered[math.ceil(0.95 * len(ordered)) - 1],
        "p99": ordered[math.ceil(0.99 * len(ordered)) - 1], "max": ordered[-1],
    }


def rows(text, name, fields):
    for match in re.finditer(rf"HR06A {name} ((?:\S+ ){{{fields - 1}}}\S+)", text):
        yield match[1].split()


def examine(path):
    run = json.loads((path / "results.json").read_text())
    text = (path / "serial.log").read_text(errors="replace") if (path / "serial.log").exists() else ""
    run["evidence"] = str(path)
    run["clock_event"] = re.findall(r"\[CLOCKEVENT\] (.*)", text)
    run["recovery"] = re.findall(r"HR06A settle (.*)", text)
    run["forced_reaps"] = list(rows(text, "reaped", 3))
    run["remote_group_reaps"] = list(rows(text, "group-reap", 4))
    run["delivery_reaps"] = list(rows(text, "delivery-reap", 2))
    run["delivery_cut"] = re.findall(r"\[HR06A-CUT\] (.*)", text)
    assert len(run["delivery_reaps"]) <= len(run["delivery_cut"])
    run["vfs_settlement"] = "settlement confirmed before ACPI S5" in text
    run["timeout_ns"] = {}
    for mode in ["absolute", "legacy"]:
        by_size = {request: [] for request in DEADLINES_US}
        for encoding, iteration, us, start, deadline, returned in rows(text, "timeout", 6):
            if mode == encoding:
                us, start, deadline, returned = map(int, [us, start, deadline, returned])
                assert returned >= start
                by_size[us].append(returned - (deadline if mode == "absolute" else start + us * 1000))
        run["timeout_ns"][mode] = {size: stats(values) for size, values in by_size.items()}
        run["timeout_ns"][mode]["all"] = stats(value for values in by_size.values() for value in values)
        if run["status"] == "PASS":
            assert all(len(values) == 8 for values in by_size.values())
    assert run["timeout_ns"]["absolute"]["all"].get("min", 0) >= 0

    race = {}
    for raw in rows(text, "race", 8):
        message, outcome, start, deadline, dispatch, submit, returned, received = raw
        message, start, deadline, dispatch, submit, returned, received = map(
            int, [message, start, deadline, dispatch, submit, returned, received]
        )
        assert message not in race
        assert received >= returned >= start
        if outcome == "timeout":
            assert returned >= deadline
        race[message] = dict(outcome=outcome, start=start, deadline=deadline,
                             dispatch=dispatch, submit=submit, returned=returned, received=received)
    run["races"] = dict(Counter(row["outcome"] for row in race.values()))
    run["queued_receive_ns"] = stats(row["returned"] - row["start"] for row in race.values()
                                     if row["outcome"] == "delivery" and row["deadline"] == 0)
    run["race_delivery_ns"] = stats((row["returned"] if row["outcome"] == "delivery" else row["received"])
                                    - row["submit"] for row in race.values())
    run["delayed_delivery_ns"] = stats(row["returned"] - row["submit"] for key, row in race.items()
                                       if key % 4 == 1 and row["outcome"] == "delivery")
    trace = {int(key): ast.literal_eval(receipt) for key, receipt in
             re.findall(r"HR06A trace (\d+) (\[[0-9, ]+\])", text)}
    if trace:
        late_enqueues = []
        phases = {name: [] for name in ["entry_to_registration", "claim_to_ready",
                                        "ready_to_running", "running_to_replay",
                                        "replay_to_user", "expiration_detection_lateness"]}
        for key, receipt in trace.items():
            calls, registration, generation, claim, ready, running, replay, status = receipt[:8]
            if len(receipt) == 10 and receipt[8]:
                assert status == 8 and claim <= receipt[8] <= replay and receipt[9] >= 1
                late_enqueues.append({"message_id": key, "claim": claim, "enqueue": receipt[8],
                                      "replay": replay, "queue_depth": receipt[9]})
            if not generation:
                assert calls == 1
                continue
            assert registration <= claim <= ready <= running <= replay
            if key in race:
                row = race[key]
                assert (status == 8) == (row["outcome"] == "timeout")
                assert replay <= row["returned"]
                phases["entry_to_registration"].append(registration - row["start"])
                phases["replay_to_user"].append(row["returned"] - replay)
                if status == 8:
                    assert claim >= row["deadline"]
                    phases["expiration_detection_lateness"].append(claim - row["deadline"])
            phases["claim_to_ready"].append(ready - claim)
            phases["ready_to_running"].append(running - ready)
            phases["running_to_replay"].append(replay - running)
        run["trace_statuses"] = dict(Counter(receipt[7] for receipt in trace.values() if receipt[2]))
        run["syscalls_per_receive"] = dict(Counter(receipt[0] for receipt in trace.values()))
        run["trace_ns"] = {name: stats(values) for name, values in phases.items()}
        run["timeout_then_enqueue_before_replay"] = late_enqueues
        run["timeout_submit_before_return"] = sum(row["outcome"] == "timeout" and row["submit"] < row["returned"]
                                                 for row in race.values())

    run["frames"] = {}
    for rate, scale in [(24, 1), (30, 1), (60, 1), (24000, 1001)]:
        work = [(i, due, stamp, seen) for row in rows(text, "frame", 6)
                for r, s, i, due, stamp, seen in [tuple(map(int, row))] if (r, s) == (rate, scale)]
        events = [(i, latency) for row in rows(text, "event", 4)
                  for r, s, i, latency in [tuple(map(int, row))] if (r, s) == (rate, scale)]
        loop = [(calls, received, timeouts) for row in rows(text, "loop", 6)
                for r, s, calls, received, timeouts, _ in [tuple(map(int, row))] if (r, s) == (rate, scale)]
        if not work:
            continue
        epoch = work[0][1] - 1_000_000_000 * scale // rate
        assert [i for i, _, _, _ in work] == list(range(1, 13))
        for i, due, stamp, _ in work:
            assert due == epoch + i * 1_000_000_000 * scale // rate and stamp >= due
        assert [i for i, _ in events] == list(range(128))
        [(calls, received, timeouts)] = loop
        assert calls == received + timeouts + 1 and received == 128
        run["frames"][f"{rate}/{scale}"] = {
            "lateness_ns": stats(stamp - due for _, due, stamp, _ in work),
            "delivery_ns": stats(latency for _, latency in events),
            "receive_operations": calls, "messages": received + 1, "timeout_operations": timeouts,
            "frames_during_burst": sum(0 < seen < 128 for _, _, _, seen in work),
        }

    load = [tuple(map(int, raw)) for raw in rows(text, "contention", 3)]
    if load:
        assert len(load) == 160
        for sender in [0, 1]:
            assert [i for source, i, _ in load if sender == source] == list(range(1000 * (sender + 1), 1000 * (sender + 1) + 80))
        run["contention_delivery_ns"] = stats(latency for _, _, latency in load)
        run["cpu_work"] = re.findall(r"HR06A load (.*)", text)
    return run


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("evidence", type=Path)
    parser.add_argument("output", type=Path)
    opts = parser.parse_args()
    evidence = opts.evidence
    hosts = {}
    for name in ["host-libs-final", "recovery", "queue", "boundaries", "ownership", "event-plan",
                 "production-policy", "topology", "admission", "signals", "scheduler-timer",
                 "detector", "libc-time", "video-clock", "native-ui", "vfs-host-02"]:
        logfile = evidence / (name + ".log")
        text = logfile.read_text()
        results = re.findall(r"test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed", text)
        if not results and "\nOK\n" in text:
            results = [(number, 0) for number in re.findall(r"Ran (\d+) tests", text)]
        assert results, logfile
        hosts[name] = {"passes": sum(int(p) for p, _ in results), "failures": sum(int(f) for _, f in results)}
    runs = {result.parent.name: examine(result.parent)
            for result in sorted(evidence.glob("*/results.json"))}
    report = {
        "milestone": "SUNLIGHT-TIME-HR-06A", "date": "2026-12-19", "status": "PARTIAL",
        "time_hr_06b_ready": False, "evidence_root": str(evidence),
        "abi": {"receive": 196, "clock": 194, "sleep": 195, "deadline_domain": "monotonic ns"},
        "shared_capacity": 512, "expiration_budget": 32, "host_mixed_operations": 200000,
        "identities": {p.parent.name: p.read_text().strip() for p in sorted(evidence.glob("*/elf.sha256"))},
        "host_suites": hosts, "host_passes": sum(v["passes"] for v in hosts.values()),
        "host_failures": sum(v["failures"] for v in hosts.values()),
        "runs": runs,
        "limits": [
            "Dedicated probe executed no production UI migration.",
            "Near-deadline user submission time does not by itself establish queue publication order.",
            "The post-commit termination cut is diagnostic; production release does not expose or use the control.",
            "Internal isolated registration/cancel/queue cleanup costs and per-process timer/idle CPU census remain unmeasured.",
            "Legacy absolute milliseconds are sampled before the SDK call; tick changes during entry can move the actual legacy arm by a tick.",
            "Complete historical guest suite reruns and physical hardware are outside this evidence.",
        ],
        "retained_setup_failures": ["probe-01.build", "probe-03.build", "vfs-host.log", "queue.build",
                                    "boundaries.build", "event-plan.build"],
    }
    opts.output.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
