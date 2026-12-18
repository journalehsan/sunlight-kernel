"""Collect HR-05D receipts without rewriting source logs."""

import ast
from collections import defaultdict
import hashlib
import json
import math
from pathlib import Path
import re
from statistics import median


ROOT = Path("target/time-hr-05d")
WAIT = re.compile(r"E wait (\d+) (\d+) (\d+) (\[[\d, ]+\])")
REQUESTS = (100, 250, 500, 1000, 2000, 5000, 10000, 16667, 33333, 41667, 100000)


def distribution(samples):
    ordered = sorted(samples)
    return [len(ordered), median(ordered), ordered[math.ceil(len(ordered) * .95) - 1],
            ordered[math.ceil(len(ordered) * .99) - 1], ordered[-1]]


def timing(serial):
    snapshots = {label: (int(stamp), int(hz), ast.literal_eval(raw))
                 for label, stamp, hz, raw in re.findall(
                     r"E snap (\w+) (\d+) (\d+) (\[[\d, ]+\])", serial)}
    groups = defaultdict(lambda: defaultdict(list))
    seen = set()
    early = duplicates = 0
    for load, request, row, raw in WAIT.findall(serial):
        key = tuple(map(int, (load, request, row)))
        duplicates += key in seen
        seen.add(key)
        start, target, _, detect, ready, running, end, programmed, _, cost, irq = (
            ast.literal_eval(raw))
        early += end < target or bool(detect and detect < target)
        assert target - start == int(request) * 1000
        metrics = groups[f"{load}/{request}"]
        metrics["return_ns"].append(end - target)
        if detect:
            metrics["detection_ns"].append(detect - target)
            metrics["dispatch_ns"].append(running - ready)
            metrics["irq_minus_deadline_ns"].append(irq - target)
            if programmed and cost:
                metrics["irq_minus_programmed_target_ns"].append(irq - programmed)
                metrics["program_ns"].append(round(cost * 1e9 / snapshots["start"][1]))
    expected = {(load, request, index) for load in (0, 1) for request in REQUESTS
                for index in range(100 if request < 10000 else 10)}
    if not seen:
        return None
    phases = {}
    previous = snapshots.get("idle")
    for label, (stamp, hz, counters) in snapshots.items():
        if label.startswith("phase") and previous is not None:
            current = (stamp, hz, counters)
            irqs, maintenance, arms, arm_cost, irq_cost, restores, sent, busy, handled, ticks, *_ = (
                after - before for before, after in zip(previous[2], counters))
            elapsed = stamp - previous[0]
            phases[label] = dict(
                elapsed_ns=elapsed, bsp_irqs=irqs, maintenance=maintenance,
                extra_irqs=irqs-maintenance, ticks=ticks, programming=arms,
                remote_ipis=sent, ipi_busy=busy, ipi_handled=handled, restores=restores,
                mean_program_ns=round(arm_cost * 1e9 / hz / arms) if arms else None,
                mean_irq_ns=round(irq_cost * 1e9 / hz / irqs) if irqs else None,
                bracketed_bsp_percent=irq_cost * 1e11 / hz / elapsed if elapsed else None)
            previous = current
    return dict(samples=len(seen), early=early, duplicates=duplicates,
                missing=len(expected - seen), unexpected=len(seen - expected),
                metrics={key: {name: distribution(values) for name, values in metrics.items()}
                         for key, metrics in groups.items()}, phases=phases, snapshots=snapshots)


def receipts(path):
    serial = path.read_text(errors="replace")
    result = path.with_name("results.json")
    run = json.loads(result.read_text()) if result.exists() else {"status": "NO_FINAL_RECEIPT"}
    run["evidence"] = str(path.parent)
    run["serial_sha256"] = hashlib.sha256(path.read_bytes()).hexdigest()
    run["clock_event"] = re.findall(r"^\[CLOCKEVENT\] (.+)$", serial, re.M)
    run["clock_source"] = re.findall(r"^\[HR2\] online=(.+)$", serial, re.M)
    run["guest_s5_serial"] = "[ACPI] Writing S5" in serial
    run["vfs_settlement"] = "[VFS-SHUTDOWN] settlement confirmed before ACPI S5" in serial
    run["probe_exit"] = "HR done" in serial
    if run["guest_s5_serial"] and run.get("shutdown_exit") == 0:
        run["shutdown_verified"] = True
        if run.get("error") == "Missing clean guest shutdown":
            run["harness_classification"] = "original parser expected the legacy syscall receipt"
    else:
        run["shutdown_verified"] = False
    run["timing"] = timing(serial)
    run["ordinary_samples"] = len(re.findall(r"^HR wait ", serial, re.M))
    run["profile_receipts"] = re.findall(
        r"^(?:D (?:snapshot|profile|fairness|minute)|E stats|A resources end|HR FAIL) .+$", serial, re.M)
    return run


def main():
    runs = {path.parent.name: receipts(path) for path in sorted(ROOT.glob("*/serial.log"))}
    tests = {}
    for log in sorted(ROOT.glob("*.log")):
        serial = log.read_text(errors="replace")
        counts = re.findall(r"test result: ok\. (\d+) passed", serial)
        if counts:
            tests[log.stem] = sum(map(int, counts))
        if log.stem == "detector" and re.search(r"Ran 2 tests.*\n\nOK", serial):
            tests[log.stem] = 2
    report = {
        "milestone": "SUNLIGHT-TIME-HR-05D",
        "status": "QUALIFICATION_INCOMPLETE",
        "hr05": "ISOLATED_BACKENDS_QUALIFIED_PRODUCTION_ONE_SHOT_NOT_APPROVED",
        "production_activation": False,
        "ordinary_default": "lapic-periodic",
        "tsc_deadline": "diagnostic-only",
        "hr06_ready": False,
        "candidate_feature": "time_hr_auto_qualification",
        "candidate_envelope": "Intel KVM, xAPIC MMIO BSP, 1/2/4 logical CPUs, admitted TSC/PM and 61.875–63.125 MHz divided rate",
        "activation_gates_open": [
            "Repeat candidate-versus-periodic fairness with qualified source in both",
            "Native multimedia, desktop clock, and wider legacy timeout coverage",
            "Complete candidate delivery matrix without counting safe periodic fallbacks",
            "Only after those pass, qualify one-shot in the actual final ordinary configuration",
        ],
        "notes": [
            "Original statuses are retained even when the raw S5 receipt disproves a harness classification.",
            "A guest PASS establishes probe completion in the backend actually observed.",
        ],
        "stats": ["n", "median", "p95", "p99", "max"],
        "evidence": str(ROOT),
        "tests": tests,
        "host_passes": sum(tests.values()),
        "runs": runs,
        "builds": {path.stem: re.findall(r"^([0-9a-f]{64})(?: |$)",
                                        path.read_text(), re.M)
                   for path in sorted(ROOT.glob("*.build"))
                   if ".app." not in path.name},
    }
    print(json.dumps(report, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
