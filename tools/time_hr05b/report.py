"""Summarize retained guest attempts; keep boot, timer and recovery verdicts separate."""

import argparse
import ast
from collections import defaultdict
import hashlib
import json
import math
from pathlib import Path
import re
import statistics


def stats(values):
    ordered = sorted(values)
    if not ordered:
        return []
    size = len(ordered)
    return [size, ordered[0], statistics.median(ordered),
            ordered[math.ceil(size * .95) - 1],
            ordered[math.ceil(size * .99) - 1], ordered[-1]]


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def windows(text):
    return {
        label: [int(ns), int(hz), *ast.literal_eval(counters)]
        for label, ns, hz, counters in re.findall(
            r"B snap (\w+) (\d+) (\d+) (\[[\d, ]+\])", text
        )
    }


def phase(previous, current):
    delta = [last - first for first, last in zip(previous, current)]
    ns, _, irq, callbacks, arms, arm_cycles, handler, restores, sent, busy, handled, ticks = delta[:12]
    return dict(ns=ns, hardware_irqs=irq, maintenance_callbacks=callbacks,
                validation_callbacks=callbacks, global_tick_advance=ticks, programs=arms,
                mean_program_ns=round(arm_cycles * 1e9 / current[1] / arms) if arms else None,
                mean_irq_body_ns=round(handler * 1e9 / current[1] / irq) if irq else None,
                restores=restores, remote_sent=sent, remote_busy=busy, remote_handled=handled)


def profile(text, full):
    population = [100, 250, 500, 1000, 2000, 5000, 10000, 16667, 33333, 41667, 100000]
    expected = {(load, us, index) for load in range(2 if full else 1)
                for us in population for index in range(100 if us < 10000 else 10)}
    snapshots = windows(text)
    hz = snapshots.get("start", [0, 1])[1]
    grouped = defaultdict(lambda: defaultdict(list))
    seen = set()
    early = duplicate = immediate = 0
    for load, us, index, row in re.findall(r"E wait (\d+) (\d+) (\d+) (\[[\d, ]+\])", text):
        load, us, index = map(int, (load, us, index))
        key = load, us, index
        duplicate += key in seen
        seen.add(key)
        start, target, registration, detection, ready, dispatch, end, armed, _, cost, irq = ast.literal_eval(row)
        assert target - start == us * 1000
        early += end < target or (detection != 0 and detection < target)
        samples = grouped[f"{load}_{us}"]
        samples["userspace_overshoot"].append(end - target)
        samples["entry_to_registration_stamp"].append(registration - start)
        if not detection:
            immediate += 1
            continue
        for name, value in dict(
            irq_lateness=irq - armed, irq_relative_to_request=irq - target,
            detection=detection - target, irq_to_detection=detection - irq,
            detection_to_ready_stamp=ready - detection, ready_to_dispatch=dispatch - ready,
            dispatch_to_return=end - dispatch, arm_bracket=round(cost * 1e9 / hz),
        ).items():
            samples[name].append(value)
    pacing = defaultdict(list)
    for rate, scale, index, start, end in re.findall(r"E frame (\d+) (\d+) (\d+) (\d+) (\d+)", text):
        rate, scale, index, start, end = map(int, (rate, scale, index, start, end))
        rows = pacing[rate]
        assert index == len(rows)
        rows.append((start, end, scale))
    frames = {}
    for rate, rows in pacing.items():
        start, _, scale = rows[0]
        ideal = [start + index * 10**9 * scale // rate for index in range(len(rows) + 2)]
        actual = [start] + [sample[1] for sample in rows]
        intervals = [after - before for before, after in zip(actual, actual[1:])]
        interval_errors = [abs(interval - (ideal[index + 1] - ideal[index]))
                           for index, interval in enumerate(intervals)]
        lateness = [end - target for end, target in zip(actual[1:], ideal[1:])]
        frames[rate] = dict(intervals=len(rows), duration=actual[-1] - start,
                            cumulative_drift=actual[-1] - ideal[-2], maximum_interval=max(intervals),
                            absolute_interval_error=stats(interval_errors), lateness=stats(lateness),
                            missed=sum(end >= next_slot for end, next_slot in zip(actual[1:], ideal[2:])),
                            early=sum(value < 0 for value in lateness))
    accounting = {}
    previous = snapshots.get("loaded", snapshots.get("start"))
    for label, current in snapshots.items():
        if label.startswith("phase") and previous:
            accounting[label] = phase(previous, current)
            previous = current
    if "start" in snapshots and "finish" in snapshots:
        accounting["whole"] = phase(snapshots["start"], snapshots["finish"])
        start, finish = snapshots["start"], snapshots["finish"]
        if conversions := finish[15] - start[15]:
            accounting["whole"]["mean_conversion_ns"] = round(
                (finish[14] - start[14]) * 1e9 / hz / conversions)
    return dict(samples=len(seen), early=early, duplicates=duplicate,
                missing=len(expected - seen), unexpected=len(seen - expected), immediate=immediate,
                waits={key: {name: stats(series) for name, series in metrics.items()}
                       for key, metrics in grouped.items()},
                frames=frames, accounting=accounting, snapshots=snapshots)


def attempt(receipt, root):
    info = json.loads(receipt.read_text())
    info["evidence"] = str(receipt.parent.relative_to(root))
    serial = receipt.with_name("serial.log")
    if not serial.exists():
        return info
    text = serial.read_text(errors="replace")
    info["serial_sha256"] = digest(serial)
    info["source_qualification"] = re.findall(r"\[HR2\] online=[^\n]+", text)
    info["cpuid"] = re.findall(r"\[HR2\] cpu=[^\n]+", text)
    info["firmware"] = "Q35 OVMF" if "-bios" in info.get("command", []) else "PC BIOS"
    info["switches"] = re.findall(r"B switch [^\n]+", text)
    info["deadline_selected"] = any(row.startswith("B switch 2 2 ") for row in info["switches"])
    info["independent_recovery"] = False
    info["remote_cancel"] = re.findall(r"B remote_cancel [^\n]+", text)
    info["diagnostic_faults"] = re.findall(r"HR batch 8 \d+ (?:69|70) [^\n]+", text)
    info["final_snapshots"] = windows(text)
    info["deadline_operation"] = (
        info["status"] == "PASS" and info["deadline_selected"]
        and info["final_snapshots"].get("restored", [0] * 17)[16] > 0
    )
    info["ordinary_waits"] = len(re.findall(r"HR wait ", text))
    info["prior_probe_waits"] = len(re.findall(r"E wait ", text))
    info["lifecycle_receipts"] = re.findall(r"(?:A resources end|HR killed|B process_exit) [^\n]+", text)
    info["sustained_windows"] = re.findall(r"B phase [^\n]+", text)
    info["ownership"] = []
    for raw, count, live in re.findall(r"E stats (\[[\d, ]+\]) (\d+) (\d+)", text):
        info["ownership"] = [*ast.literal_eval(raw)[:4], int(count), int(live)]
    info["profiles"] = {
        mode: profile(segment, receipt.parent.name.startswith("full"))
        for mode, segment in re.findall(r"B begin (\d+)\n(.*?)(?=B end \1|\Z)", text, re.S)
    }
    return info


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("evidence", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    root = args.evidence
    attempts = {str(path.parent.relative_to(root)): attempt(path, root)
                for path in sorted(root.rglob("results.json"))}
    tests = {}
    for path in sorted(root.glob("*.log")):
        content = path.read_text(errors="replace")
        sections = re.findall(r"test result: ok\. (\d+) passed", content)
        if sections:
            tests[path.stem] = sum(map(int, sections))
        elif path.stem == "detector" and "\nOK" in content:
            tests["detector"] = 2
    completed = [profile for run in attempts.values() if run["status"] == "PASS"
                 for profile in run.get("profiles", {}).values()]
    report = dict(
        milestone="SUNLIGHT-TIME-HR-05B", evidence=str(root), default_backend="periodic LAPIC",
        operational_status="PASS_ISOLATED" if any(
            run.get("deadline_operation") for run in attempts.values()
        ) else "NOT_DEMONSTRATED",
        independent_recovery=False, production_selection_ready=False,
        hr05c="Ready for independent event and BSP recovery design only.",
        stat_columns=["n", "min", "median", "p95", "p99", "max"], timing_units="ns",
        ownership_columns=["registrations", "expirations", "cancellations", "peak", "outstanding", "live_slots"],
        historical_hr05a="sunlight-time-hr-05a-results.json",
        tests=tests, host_pass=sum(tests.values()),
        mixed_operations={"existing_countdown_and_heap_model": 120_000, "deadline_owner_model": 120_000},
        qualifications=[name for name, run in attempts.items() if run.get("deadline_operation")],
        guest_completion={status: sum(run["status"] == status for run in attempts.values())
                          for status in ("PASS", "FAIL")},
        totals={name: sum(profile[name] for profile in completed)
                for name in ("samples", "early", "missing", "duplicates", "unexpected")},
        builds={str(path.relative_to(root)): path.read_text().splitlines()[-1]
                for path in sorted(root.rglob("*.build")) if path.with_suffix(".iso").exists()},
        attempts=attempts,
    )
    args.output.write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
