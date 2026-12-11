#!/usr/bin/env python3
"""Measure isolated HID reports received during a traced USB storage data TD."""

import argparse
import json
import math
from pathlib import Path
import re
import statistics


def measure(lines):
    active = None
    sequence = 0
    completed = set()
    pending = {}
    samples = []
    ambiguous = 0
    for line in lines:
        if match := re.search(r" bulk-submit endpoint=(\d+) trb=(0x[0-9a-f]+)", line):
            sequence += 1
            active = sequence, match.groups()
        elif match := re.search(r" bulk-complete endpoint=(\d+) trb=(0x[0-9a-f]+)", line):
            if active and active[1] == match.groups():
                completed.add(active[0])
            active = None
        elif "[USB-MSC-R3] cancelled" in line or "faulted=true" in line:
            active = None
        if match := re.match(r"\[USB-HID-RX\] time=(\d+) gen=(\d+) slot=(\d+)", line):
            timestamp, generation, slot = map(int, match.groups())
            if pending.pop(generation, None) is not None:
                ambiguous += 1
            if active is not None:
                pending[generation] = timestamp, slot, active
        if match := re.match(r"\[USB-HID-PUB\] time=(\d+) (mouse|keyboard)=(\d+)", line):
            timestamp, kind, generation = match.groups()
            sample = pending.pop(int(generation), None)
            if sample is None or (kind == "mouse" and "ack=true" not in line):
                continue
            received, slot, transfer = sample
            samples.append(dict(kind=kind, slot=slot, received_ms=received,
                                latency_ms=int(timestamp)-received, td=transfer[0],
                                during=active == transfer))
    for sample in samples:
        sample["during"] &= sample["td"] in completed
    values = sorted(sample["latency_ms"] for sample in samples)
    return dict(samples=samples, superseded=ambiguous, unpaired=len(pending),
                distribution_ms=dict(min=values[0], median=statistics.median(values),
                                     p95=values[math.ceil(.95*len(values))-1],
                                     p99=values[math.ceil(.99*len(values))-1], max=values[-1])
                if values else None)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("serial", type=Path)
    parser.add_argument("--require-overlap", action="store_true")
    args = parser.parse_args()
    result = measure(args.serial.read_text(errors="replace").splitlines())
    print(json.dumps(result, indent=2))
    if args.require_overlap and {s["kind"] for s in result["samples"] if s["during"]} != {"keyboard", "mouse"}:
        raise SystemExit("Both input routes must acknowledge a report before its storage TD completes")
