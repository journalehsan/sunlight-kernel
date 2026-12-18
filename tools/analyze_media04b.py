"""Summarize complete and partial serial receipts without silently filling gaps."""
import hashlib
import itertools
import json
import math
import re
import statistics
from pathlib import Path

ROOT = Path("target/media04b")


def dist(values):
    ordered = sorted(values)
    count = len(ordered)
    if not count:
        return [0]
    return [count, *[round(value, 4) for value in (
        ordered[0], statistics.median(ordered), ordered[math.ceil(.95 * count)-1],
        ordered[math.ceil(.99 * count)-1], ordered[-1])]]


def summarize(path, extended_hash):
    log = (path / "serial.log").read_text(errors="replace")
    report = json.loads((path / "results.json").read_text())
    result = {key: val for key, val in report.items() if key != "command"}

    def records(label):
        return re.findall(r"\[M4\] " + label + r" ([^\n]+)", log)

    def numbers(label):
        return [list(map(int, re.findall(r"\d+", line))) for line in records(label)]

    result.update(mode=records("mode"), injected=records("injected"),
                  eof=numbers("eof"), cleanup=numbers("cleanup"),
                  stop=numbers("stop"), controls={key: numbers(key) for key in
                  ("Paused", "Playing", "restart", "step") if records(key)})
    if not records("start"):
        return result
    width, height, scale, rate, anchor, origin, startup = numbers("start")[0]
    hz = int(re.search(r"tsc_hz=(\d+)", log)[1])
    unit = 1000 / hz
    period = 1000 * scale / rate
    result.update(hz=hz, size=[width, height], interval_ms=period, startup_ms=startup/1e6)
    rows = numbers("f")
    waits = numbers("w")
    eof = result["eof"]
    if eof and not result["controls"]:
        elapsed = (eof[-1][3] - origin) * unit
        expected = sum(entry[1] for entry in eof) * period
        result.update(duration_ms=round(elapsed, 4), error_ms=round(elapsed-expected, 4),
                      guest_ms=(eof[-1][2]-anchor)/1e6,
                      boundary_error_ms=[round((entry[3]-origin)*unit -
                        sum(item[1] for item in eof[:index+1])*period, 3)
                        for index, entry in enumerate(eof)])
    if not rows:
        result["trace_complete"] = False
        return result
    if any(len(row) not in (16, 17) for row in rows) or any(len(row)!=9 for row in waits):
        result["trace_error"] = "malformed record"
        return result
    mode = (result["mode"] or ["A"])[0].split()[0]
    null = mode in ("C", "D")
    result["frames"] = len(rows)
    result["replies"] = sum(row[14] for row in rows)
    result["duplicates"] = len(rows)-len({tuple(row[:2]) for row in rows})
    result["order_errors"] = sum(row[1] != (prior[1]+1 if row[0] == prior[0] else 0)
                                 or row[0] < prior[0] for prior, row in zip([[0,-1]]+rows, rows))
    result["pts_errors"] = sum(row[1] != row[2] for row in rows)
    generations = max([entry[0] for entry in eof+rows+numbers("restart")])
    count = {"MAIN.AVI":120, "LONG.AVI":1440, "WIDE.AVI":150}[report["fixture"]]
    if report["sha256"] == extended_hash:
        count = 1800
    if result["stop"]:
        submitted, cancelled, lost = result["stop"][0][3:6]
        result["accounting"] = [generations*count, submitted, 0, cancelled,
                                 generations*count-submitted-cancelled]
        result["trace_complete"] = (submitted == len(rows) and not lost and
            (not records("export") or (not numbers("export")[0][1] and
             len(waits) == sum(result["stop"][0][6:9]))))
        result["settled"] = bool(result["cleanup"] and result["status"] == "PASS" and
            result["cleanup"][0][:4] == [3,0,0,0] and result["cleanup"][0][5] ==
            result["cleanup"][0][6] and result["cleanup"][0][7] == 0)
        result["identity_ok"] = bool(result["trace_complete"] and
            not (result["duplicates"] or result["order_errors"] or result["pts_errors"]) and
            all(row[14] == int(not null) for row in rows) and
            all(entry[1] == count and entry[5] == int(mode=="E") and
                sum(row[0]==entry[0] for row in rows) == count for entry in eof) and
            result["accounting"][-1] >= 0)
    if records("exported"):
        result["export_ms"] = round((numbers("exported")[0][0]-numbers("export")[0][0])*unit, 3)
    stages = {}
    for name, start, end in (("packet",4,5), ("decode",6,7), ("prepare",4,9),
                              ("ready_to_publish",9,10), ("canvas",10,11),
                              ("commit",11,13), ("total",4,13), ("visibility",11,16),
                              ("ipc",16,13)):
        if null and name in ("commit","canvas","visibility","ipc"):
            continue
        if mode == "E" and name in ("packet","decode"):
            continue
        durations = [(row[end]-row[start])*unit for row in rows if len(row)>max(start,end)]
        if durations:
            stages[name] = dist(durations)
            stages[name+"_sum"] = round(sum(durations), 3)
    stages["source"] = dist(row[8]*unit for row in rows)
    stages["source_sum"] = round(sum(row[8]*unit for row in rows), 3)
    playing = [wait for wait in waits if wait[2] == 0]
    stages["snapshot"] = dist((wait[5]-wait[4])*unit for wait in playing if wait[5])
    stages["requested"] = dist(wait[3] for wait in playing)
    stages["tick_overrun"] = dist((wait[6]-wait[4])*unit-wait[3] for wait in playing if wait[8])
    stages["event_wall"] = dist((wait[6]-wait[4])*unit for wait in playing)
    stages["snapshot_sum"] = round(sum((wait[5]-wait[4])*unit for wait in playing if wait[5]), 3)
    stages["event_sum"] = round(sum((wait[6]-wait[4])*unit for wait in playing), 3)
    stages["post_snapshot_tick"] = dist((wait[6]-wait[5])*unit for wait in playing
                                        if wait[5] and wait[8])
    stages["overload_or_short_poll"] = dist((wait[6]-wait[4])*unit for wait in playing
                                            if wait[3] == 1)
    result["work"] = dict(decoded=1 if mode=="E" else len(rows)+sum(
        stop[4] for stop in result["stop"]), snapshots=sum(bool(wait[5]) for wait in waits),
        ticks=sum(wait[8] for wait in waits), display_commits=result["replies"])
    if not result["controls"]:
        stages["dispatch_to_next_work"] = dist((min(next_row[10], next_row[4]
            if next_row[4] >= wait[6] else next_row[10])-wait[6])*unit
            for index, wait in enumerate(playing) if wait[1] < len(rows)
            and (index+1 == len(playing) or playing[index+1][1] != wait[1])
            for next_row in [rows[wait[1]]] if next_row[10] >= wait[6])
    result["stages_ms"] = stages
    if not result["controls"]:
        intervals = [(right[11]-left[11])*unit for left, right in zip(rows, rows[1:])]
        late = [(row[11]-origin)*unit-(row[3]-anchor)/1e6 for row in rows]
        guest = [(row[12]-row[3])/1e6 for row in rows]
        gaps = [index for index, row in enumerate(rows) if not null and (row[13]-row[11])*unit >= 10]
        stages["commit_ge10_spacing_frames"] = dist(b-a for a,b in zip(gaps,gaps[1:]))
        stages["ready_margin"] = dist((row[3]-anchor)/1e6-(row[9]-origin)*unit for row in rows)
        result["pacing"] = dict(interval=dist(intervals), signed=dist(late), guest=dist(guest),
            positive=dist(value for value in late if value>0),
            early=dist(-value for value in late if value<0),
            expired=sum(value>=period for value in late),
            guest_expired=sum(value>=period for value in guest),
            longest_late=max((len(list(group)) for flag, group in itertools.groupby(
                late, key=lambda value: value>0) if flag), default=0),
            mae=round(statistics.mean(abs(value-period) for value in intervals), 4) if intervals else None,
            sd=round(statistics.pstdev(intervals), 4) if intervals else None)
    return result


if __name__ == "__main__":
    extended_hash = hashlib.sha256((ROOT/"extended/WIDE.AVI").read_bytes()).hexdigest()
    runs = {}
    for receipt in sorted(ROOT.glob("*/results.json")):
        attempt = receipt.parent
        result = summarize(attempt, extended_hash)
        runs[attempt.name] = result
        stages = result.get("stages_ms", {})
        print(attempt.name, result["status"], result.get("frames"), result.get("duration_ms"),
              result.get("trace_complete"), *[stages.get(key,[None]*4)[3] if len(stages.get(key,[]))>3
              else "-" for key in ("source","decode","commit","snapshot","tick_overrun")])
    tests = [sum(map(int, re.findall(r"test result: ok. (\d+) passed", log.read_text())))
             for log in sorted(ROOT.glob("test?.log"))]
    ledger = dict(status="PARTIAL", root=str(ROOT), host_passed=tests, runs=runs,
                  distribution="count min median p95 p99 max; ms except labeled counts",
                  accounting="expected submitted dropped cancelled remaining; strict only",
                  reference="TSC relative to start, PIT calibration; not physical presentation")
    ledger["prelaunch"] = ["extended: output already existed (fixture directory); rerun as sustained",
                           "native.log: combined allocator conflict; separate builds passed"]
    ledger["historical_tcg"] = summarize(Path("target/media04a/tcg"), extended_hash)
    ledger["scope"] = dict(scanout="unobserved", production_change=False,
                           prefetch="defer", high_resolution_audit=True, media05="blocked")
    (ROOT/"metrics.json").write_text(json.dumps(ledger,indent=2)+"\n")
