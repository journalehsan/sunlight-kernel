"""Summarize retained M4 receipts. All stage distributions are milliseconds."""
import itertools
import json
import math
from pathlib import Path
import re
import statistics

ROOT = Path("target/media04a")


def dist(samples):
    values = sorted(samples)
    if not values:
        return []
    return [len(values), *[round(number, 5) for number in (
        values[0], statistics.median(values), values[math.ceil(len(values)*.95)-1],
        values[math.ceil(len(values)*.99)-1], values[-1])]]


def analyze(path):
    report = json.loads(path.read_text())
    record = {key: value for key, value in report.items() if key not in ("command", "captures")}
    log = (path.parent / "serial.log").read_text(errors="replace")
    lines = re.findall(r"\[M4\] ([^\n]+)", log)
    record["events"] = [line for line in lines if not line.startswith("f ")]
    if report["status"] != "PASS" and not any(line.startswith("stop ") for line in lines):
        return record
    frames = [json.loads(line[2:]) for line in lines if line.startswith("f ")]
    start = next(line.split() for line in lines if line.startswith("start "))
    width, height, scale, rate, anchor, origin, startup = map(int, start[1:-1])
    ends = [list(map(int, line.split()[1:])) for line in lines if line.startswith("eof ")]
    stop = next(line for line in lines if line.startswith("stop "))
    _, _, iterations, submissions, cancelled, omitted = map(int, stop.split()[1:7])
    cleanup = None
    if report["status"] == "PASS":
        cleanup = list(map(int, lines[-1].split()[1:]))
        assert cleanup[:4] == [3, 0, 0, 0] and cleanup[5] == cleanup[6] and cleanup[7] == 0
    elif len(frames) != submissions:
        record["partial_rows"] = len(frames)
        return record
    assert not omitted
    hz = int(re.search(r"TSC calibrated ~(\d+) Hz", log)[1])
    ms = hz / 1000
    period = 1000 * scale / rate
    sent = [row for row in frames if row[14]]
    automatic = [row for row in sent if not row[15]]
    assert len(sent) == submissions
    assert all(row[1] == row[2] for row in frames)
    for generation, group in itertools.groupby(frames, key=lambda row: row[0]):
        indices = [row[1] for row in group]
        assert indices == list(range(len(indices)))
    assert [row[0] for row in frames] == sorted(row[0] for row in frames)
    for generation, count, *_ in ends:
        assert [row[1] for row in frames if row[0] == generation] == list(range(count))
        assert any(row[:2] == [generation, count-1] for row in sent)
    dropped = [row[:2] for row in frames if not row[14]]
    assert not dropped or start[-1] == "true"
    late = [(row[12]-row[3])/1e6 for row in automatic]
    assert min(late) >= 0
    intervals = [(right[11]-left[11])/ms for left, right in zip(sent, sent[1:])
                 if left[0] == right[0]]
    boundaries = [(right[11]-left[11])/ms for left, right in zip(sent, sent[1:])
                  if left[0] != right[0]]
    stages = dict(interval=dist(intervals), lateness=dist(late), boundary=dist(boundaries),
                  io=dist(row[8]/ms for row in frames),
                  parse_residual=dist((row[5]-row[4]+row[9]-row[7]-row[8])/ms for row in frames))
    for key, before, after in (("extract",4,5), ("decode",6,7), ("wait_to_publish",9,10),
                               ("canvas",10,11), ("commit",11,13), ("prepare",4,9)):
        samples = frames if key in ("extract", "decode", "prepare") else sent
        stages[key] = dist((row[after]-row[before])/ms for row in samples)
    record.update(dimensions=[width,height], fps=[rate,scale], tsc_hz=hz, startup_ms=startup/1e6,
                  first_submit_ms=(sent[0][11]-origin)/ms, iterations=iterations,
                  extracted=len(frames)+cancelled, decoded=len(frames)+cancelled, submitted=submissions,
                  replies=sum(row[14] for row in frames), cancelled=cancelled, expired_drops=dropped,
                  duplicates=0, early=0, late=sum(value>0 for value in late),
                  missed_intervals=sum(value>=period for value in late),
                  consecutive_late=max((len(list(group)) for flag, group in
                                        itertools.groupby(late, key=lambda value:value>0) if flag),default=0),
                  event_ms=[round(value/ms,3) for value in json.loads(re.findall(r"\[.*?\]",stop)[2])],
                  cleanup=cleanup, ms=stages)
    if ends and report["case"] not in ("near", "controls"):
        expected = sum(row[1] for row in ends)*period
        elapsed = (ends[-1][2]-anchor)/1e6
        record.update(expected_ms=expected, elapsed_ms=elapsed, absolute_error_ms=abs(elapsed-expected),
                      tsc_elapsed_ms=(ends[-1][3]-origin)/ms, submitted_fps=submissions*1000/elapsed)
        if report["case"] == "loop":
            assert len(ends) >= 12 and len({tuple(row[4:]) for row in ends}) == 1
            record["loop_errors_ms"] = [(row[2]-anchor)/1e6-5000*row[0] for row in ends]
    return record

if __name__ == "__main__":
    runs = {}
    for path in sorted(ROOT.glob("*/results.json")):
        name = path.parent.name
        print(name, flush=True)
        runs[name] = analyze(path)
    totals = []
    for label in ("0-final", "1", "2"):
        log = (ROOT / f"test{label}.log").read_text()
        assert "FAILED" not in log
        totals.append(sum(map(int,re.findall(r"test result: ok. (\d+) passed", log))))
    ledger = dict(stage="SUNLIGHT-MEDIA-04A", root=str(ROOT), host_passed=totals,
                  distribution=["n","min","median","p95","p99","max"],
                  visual=json.loads((ROOT / "visual/matches.json").read_text()), runs=runs)
    (ROOT / "metrics.json").write_text(json.dumps(ledger,indent=2)+"\n")
