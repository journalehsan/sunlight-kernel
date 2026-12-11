"""Summarize closed 09E runs without counting incomplete replay attempts."""

import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import re


def audit(directory):
    cells = {}
    attempts = []
    for path in sorted(directory.rglob("command.json")):
        work = path.parent
        cmd = json.loads(path.read_text())
        if not (work / "trace-events").exists():
            continue
        if not (work / "media-hashes.json").exists():
            attempts.append([str(work.relative_to(directory)), "not closed"])
            continue
        sha = hashlib.sha256((work / "fixture.img").read_bytes()).hexdigest()
        hashes = json.loads((work / "media-hashes.json").read_text())
        if hashes != dict(before=sha, after=sha):
            raise ValueError(f"fixture changed: {work}")
        trace = (work / "xhci.trace").read_text()
        cdb = [line for line in trace.splitlines() if "scsi_disk_new_request" in line]
        if not cdb or any(not re.fullmatch(r"scsi_disk_new_request Command: .* data=(00|03|12|1a|25|28|5a|88|9e)( [0-9a-f]{2})*\s*", line) for line in cdb):
            raise ValueError(f"missing or unexpected CDB: {work}")
        if any("usb-storage," in arg for arg in cmd):
            raise ValueError(f"storage present at startup: {work}")
        cell = ("OVMF" if "ovmf" in cmd[cmd.index("-bios") + 1].lower() else "SeaBIOS",
                int(cmd[cmd.index("-smp") + 1]))
        stats = cells.setdefault(cell, Counter())
        stats["closed"] += 1
        stats["commands"] += len(cdb)
        log = work / "events.jsonl"
        if not log.exists():
            attempts.append([str(work.relative_to(directory)), "no active case"])
            continue
        case = None
        result = None
        replay = None
        for row in map(json.loads, log.read_text().splitlines()):
            if row["event"] == "begin":
                if case:
                    raise ValueError(f"missing end of {case}: {work}")
                case = row["action"]
                result = replay = None
            elif row["event"] == "retirement":
                replay = row
                if replay["old"] == replay["replacement"] or replay["old_generation"] == replay["new_generation"]:
                    raise ValueError(f"ambiguous replay: {work}")
            elif row["event"] == "result":
                result = row
            elif row["event"] == "pass":
                if row["action"] != case or (case != "queued" and not result):
                    raise ValueError(f"unmatched result: {work}")
                if case == "retirement" and not replay:
                    raise ValueError(f"missing native replay: {work}")
                stats[case] += 1
                case = None
        if case:
            attempts.append([str(work.relative_to(directory)), f"incomplete {case}"])
    return {"cells": {f"{firmware}/{cpus}": dict(stats) for (firmware, cpus), stats in sorted(cells.items())},
            "incomplete": attempts}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    print(json.dumps(audit(parser.parse_args().directory), indent=2))
