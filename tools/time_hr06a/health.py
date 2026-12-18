"""Join one ordinary guest's serial observations to its retained kernel ELF."""
import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path
import re
import subprocess


def build_id(elf):
    notes = subprocess.check_output(["readelf", "-n", elf], text=True)
    return re.search(r"Build ID: ([a-f0-9]{40})\b", notes)[1]


def fields(line):
    return dict(re.findall(r"(\w+)=([^\s]+)", line))


def observations(serial, expected_build, cpus):
    faults = []
    builds = []
    samples = []
    transactions = defaultdict(list)
    for number, line in enumerate(serial.splitlines(), 1):
        if re.search(r"\[(?:FAULT|KERNEL PANIC|KCRASH)\]", line):
            faults.append(dict(line=number, receipt=line[:512]))
        if line.startswith("[KBUILD] "):
            builds.append(fields(line))
        if line.startswith("[KHEALTH] "):
            samples.append(fields(line))
        if line.startswith("HR06-TX "):
            record = fields(line)
            if record.get("v") == "1" and {"id", "stamp", "stage"} <= record.keys():
                key = (record["id"], record["stamp"])
                transactions[key].append(dict(stage=record["stage"], line=number))
    shutdown = [row for row in samples if row.get("phase") == "shutdown"]
    observed = [row.get("cpu") for row in shutdown]
    complete = sorted(observed, key=str) == sorted(map(str, range(cpus))) and all(
        row.get("v") == "1" and row.get("last_timer", "").isdigit()
        and row.get("switches", "").isdigit() and row.get("tick", "").isdigit()
        and row.get("source") in {"ticks", "tsc", "acpi-pm"}
        and row.get("event") in {"lapic-periodic", "lapic-oneshot", "tsc-deadline"}
        for row in shutdown
    )
    matched = (len(builds) == 1 and builds[0].get("v") == "1"
               and builds[0].get("build") == expected_build)
    return dict(builds=builds, artifact_match=matched, samples=samples,
                shutdown_observations_complete=complete, unexpected=faults,
                guest_state="faulted" if faults else "no-fault-observed",
                transactions=[dict(id=message, stamp=stamp, stages=events)
                              for (message, stamp), events in transactions.items()])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("guest", type=Path)
    parser.add_argument("elf", type=Path)
    args = parser.parse_args()
    result = json.loads((args.guest / "results.json").read_text())
    serial = (args.guest / "serial.log").read_text(errors="replace")
    summary = observations(serial, build_id(args.elf), result["cpus"])
    with args.elf.open("rb") as stream:
        summary["elf_sha256"] = hashlib.file_digest(stream, "sha256").hexdigest()
    print(json.dumps(summary, indent=2))
    if summary["unexpected"] or not summary["artifact_match"] or not summary["shutdown_observations_complete"]:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
