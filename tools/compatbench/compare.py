#!/usr/bin/env python3
"""Compare raw samples from paired compatbench JSON reports."""

import argparse
import json
import math
from pathlib import Path
import re

WORKLOADS = ("cpu", "syscall", "filesystem", "ipc")


def quantile(sorted_values, p):
    index = p * (len(sorted_values) - 1)
    lower, upper = math.floor(index), math.ceil(index)
    return sorted_values[lower] + (index - lower) * (
        sorted_values[upper] - sorted_values[lower]
    )


def timing(reports, workload):
    if not reports:
        return None, "no guest report"
    values = []
    for report in reports:
        row = report["workloads"].get(workload, {})
        status = row.get("status", "missing")
        if status != "ok":
            return None, f"{status} {row.get('error', '')}".strip()
        ops = row.get("ops_per_batch")
        raw = row.get("samples_ns")
        clock_step = report.get("observed_clock_step_ns")
        if (type(ops) is not int or ops < 1 or type(clock_step) is not int or clock_step < 1
                or not isinstance(raw, list) or len(raw) != report["sample_count"]
                or len(raw) < 3
                or any(type(ns) is not int or ns < max(1_000_000, 100 * clock_step) for ns in raw)):
            return None, "invalid samples or batch size"
        values.extend(ns / ops for ns in raw)
    values.sort()
    return (quantile(values, .5), quantile(values, .75) - quantile(values, .25)), None


def compare(alpine, helios):
    reports = alpine + helios
    if not reports:
        raise ValueError("provide at least one guest report")
    for expected, group in (("alpine", alpine), ("helios", helios)):
        if any(report.get("guest", expected) != expected for report in group):
            raise ValueError(f"expected {expected} reports")
    if any(report.get("schema") != 1 for report in reports):
        raise ValueError("unsupported report schema")
    sha = reports[0].get("binary_sha256", "")
    if not re.fullmatch("[0-9a-f]{64}", sha) or any(r.get("binary_sha256") != sha for r in reports):
        raise ValueError("guest binary SHA-256 values must match")
    for setting in ("architecture", "warmups", "sample_count"):
        if len({report[setting] for report in reports}) != 1:
            raise ValueError(f"{setting} must match across reports")
    rows = {}
    for name in WORKLOADS:
        batches = {report["workloads"].get(name, {}).get("ops_per_batch") for report in reports}
        a, a_error = timing(alpine, name)
        h, h_error = timing(helios, name)
        matched = len(batches) == 1
        paired = matched and len(alpine) == len(helios)
        rows[name] = {
            "alpine": a, "helios": h, "alpine_error": a_error, "helios_error": h_error,
            "score": 100 * a[0] / h[0] if a and h and paired else None,
            "comparison_error": None if matched else "batch sizes differ or are missing",
        }
    scored = [rows[name]["score"] for name in WORKLOADS[1:]]
    overall = math.exp(math.fsum(map(math.log, scored)) / len(scored)) if all(scored) else None
    return rows, overall


def format_timing(value):
    return f"{value[0]:,.2f} ({value[1]:,.2f})" if value else "N/A"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--alpine", type=Path, nargs="+", default=[])
    parser.add_argument("--helios", type=Path, nargs="+", default=[])
    args = parser.parse_args()
    try:
        alpine = [json.loads(path.read_text()) for path in args.alpine]
        helios = [json.loads(path.read_text()) for path in args.helios]
        rows, overall = compare(alpine, helios)
    except (OSError, ValueError, KeyError) as error:
        parser.error(str(error))
    print("Observed application performance. Alpine = 100, higher is better.")
    for label, reports in (("Alpine", alpine), ("Helios", helios)):
        print(f"{label} filesystem: " + (", ".join(sorted({r["filesystem"] for r in reports})) or "N/A"))
    if len(alpine) != len(helios):
        print("Scores unavailable because the guest report counts differ.")
    print()
    print("| Workload | Alpine median (IQR) ns/op | Helios median (IQR) ns/op | Score |")
    print("|---|---:|---:|---:|")
    for name, row in rows.items():
        score = f'{row["score"]:.2f}' if row["score"] is not None else "N/A"
        label = "CPU control" if name == "cpu" else name
        print(f"| {label} | {format_timing(row['alpine'])} | {format_timing(row['helios'])} | {score} |")
    print(f"\nOverall compatibility score {'N/A' if overall is None else f'{overall:.2f}'}")
    for name, row in rows.items():
        for field in ("alpine_error", "helios_error", "comparison_error"):
            if row[field]:
                print(f"{name} {field.replace('_', ' ')}: {row[field]}")


if __name__ == "__main__":
    main()
