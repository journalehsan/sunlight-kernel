#!/usr/bin/env python3
"""Validate DISPLAY-LATENCY-04B frame receipts and summarize matched trials."""

import argparse
import json
import math
import re
import statistics
from pathlib import Path


CASES = (
    "single", "separated", "cover25", "cover50", "cover75", "cover100",
    "alpha", "mixed", "drag", "resize", "fragments", "animated", "alpha-stack",
)
MODES = ("damage", "forced", "adaptive")
COUNTERS = (
    "prepare_ns", "coverage_ns", "application_pixels", "avoided_footprint_pixels",
    "fallbacks", "applied", "attempt", "too_few", "no_overlap", "unproven",
    "background_pixels", "desktop_source_pixels", "shadow_blends", "chrome_stores",
    "prepared_clips", "fallback_mask",
)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def distribution(values):
    ordered = sorted(values)
    count = len(ordered)
    return dict(n=count, median=statistics.median(ordered),
                p95=ordered[math.ceil(count * .95) - 1],
                p99=ordered[math.ceil(count * .99) - 1], max=ordered[-1],
                median_absolute_deviation=statistics.median(
                    abs(value - statistics.median(ordered)) for value in ordered))


def read(path, reference, *, allow_coarse=False):
    data = path.read_text(errors="replace")
    begin = re.findall(r"^DL04B BEGIN (\d+) (\d+) (\d+) (true|false) (\d+) (\d+)$", data, re.M)
    require(len(begin) == 1 and data.count("DL04B END\n") == 1, f"{path}: partial replay")
    seed, width, height, observed, warmup, frames = begin[0]
    observed = observed == "true"
    warmup, frames = int(warmup), int(frames)
    require((int(seed), width, height, warmup, frames) == (0x04B12800, "1280", "800", 8, 108),
            f"{path}: workload specification mismatch")
    clock = re.search(r"^\[CLOCKEVENT\] source=[^\n]+", data, re.M)
    qualified = bool(clock and "source=tsc " in clock[0] and " backend=lapic-oneshot " in clock[0]
                     and not re.search(r"^\[CLOCKEVENT\] transition=", data, re.M))
    require(qualified or allow_coarse, f"{path}: primary clock did not remain admitted")
    require("display_backend=VirtIO" in data and "gpu_set_scanout OK" in data,
            f"{path}: VirtIO 2D scanout did not activate")
    require(not re.search(r"\[KERNEL PANIC\]|\[KCRASH\]|\[FAULT\] (?:Page Fault|#(?:0|6|8|13)\b)", data),
            f"{path}: unexpected guest fault")
    arms = {}
    active = None
    for line in data.splitlines():
        if line.startswith("DL04B ARM "):
            _, _, case, trial, position, mode, memory = line.split()
            key = (case, int(trial), int(mode))
            require(case in CASES and int(trial) in (0, 1) and int(mode) in range(3)
                    and key not in arms, f"{path}: arm {key}")
            active = dict(position=int(position), source_bytes=int(memory), rows=[])
            arms[key] = active
        elif line.startswith("DL04B FRAME "):
            arrays = re.findall(r"\[[^\[\]]+\]", line)
            require(active is not None and len(arrays) == 1 + int(observed), f"{path}: frame shape")
            frame = json.loads(arrays[0])
            counters = json.loads(arrays[1]) if observed else []
            require(len(frame) == 6 and len(counters) == len(COUNTERS) * observed, f"{path}: frame width")
            active["rows"].append((frame, counters))
    require(len(arms) == len(CASES) * 6, f"{path}: arm count")
    results = {}
    for index, case in enumerate(CASES):
        results[case] = []
        for trial in range(2):
            baseline = arms[(case, trial, 0)]["rows"]
            trial_results = {}
            for mode, name in enumerate(MODES):
                arm = arms[(case, trial, mode)]
                position = (mode - index) % 3
                require(arm["position"] == (position if trial == 0 else 2 - position),
                        f"{path}: unexpected mode order")
                require([frame[0] for frame, _ in arm["rows"]] == list(range(warmup, frames)),
                        f"{path}: incomplete or unordered {case}/{trial}/{name}")
                metrics = dict(compose_ns=[], present_ns=[])
                if observed:
                    metrics.update({name: [] for name in COUNTERS})
                    metrics.update(processed_operations=[], avoided_operations=[])
                for (frame, counters), (base, base_counters) in zip(arm["rows"], baseline, strict=True):
                    identity = tuple(frame[:4])
                    require(identity == reference.setdefault((case, frame[0]), tuple(base[:4])),
                            f"{path}: scene, damage or pixels differ: {case}/{trial}/{name}/{frame[0]}")
                    require(not qualified or frame[4] > 0 and frame[5] > 0, f"{path}: zero timing")
                    metrics["compose_ns"].append(frame[4])
                    metrics["present_ns"].append(frame[5])
                    if observed:
                        for metric, value in zip(COUNTERS, counters, strict=True):
                            metrics[metric].append(value)
                        work_fields = (2, 10, 11, 12, 13)
                        processed = sum(counters[field] for field in work_fields)
                        metrics["processed_operations"].append(processed)
                        metrics["avoided_operations"].append(
                            sum(base_counters[field] for field in work_fields) - processed)
                trial_results[name] = dict(
                    position=arm["position"], source_bytes=arm["source_bytes"],
                    frames_with_fallback=sum(value > 0 for value in metrics.get("fallbacks", []))
                    if observed else None,
                    metrics={metric: distribution(values) for metric, values in metrics.items()
                             if qualified or not metric.endswith("_ns")},
                )
            results[case].append(trial_results)
    return dict(log=str(path), clock=clock[0] if clock else None, observer=observed,
                clock_qualified=qualified, matched_frames=len(arms) * (frames-warmup),
                per_case=results if qualified or observed else None)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("serial", type=Path, nargs="+")
    parser.add_argument("-o", "--output", type=Path, required=True)
    options = parser.parse_args()
    reference = {}
    boots = [read(path, reference) for path in options.serial]
    options.output.write_text(json.dumps(dict(boots=boots, unique_scene_frames=len(reference)),
                                         indent=2) + "\n")


if __name__ == "__main__":
    main()
