"""Validate serial receipts. Run at repository root after collecting guests."""
import hashlib
import json
from pathlib import Path
import re

root = Path("target/time-hr-03")


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def numbers(row):
    return list(map(int, re.findall(r"\d+", row)))


def analyze(path):
    receipt = json.loads(path.read_text())
    serial = path.with_name("serial.log")
    log = serial.read_text(errors="replace")
    label = Path(receipt["command"][receipt["command"].index("-cdrom")+1]).stem
    assert receipt["iso_sha256"] == digest(root / (label + ".iso"))
    boot = re.search(r'online=(\d+) result=(.*) source=\("([^"]+)", (\d+)\)', log)
    count = int(boot[1])
    assert count == receipt["cpus"]
    hz = int(re.search(r"TSC calibrated ~(\d+) Hz", log)[1]) if receipt["accelerator"] == "tcg" else 2496000000
    run = dict(status=receipt["status"], accelerator=receipt["accelerator"], kernel=label,
               online=count, firmware="Q35 OVMF" if "-bios" in receipt["command"] else "PC BIOS",
               source=boot[3], admission=boot[2], resolution_ns=int(boot[4]), tsc_scale_hz=hz,
               app=receipt["probe_sha256"], serial=digest(serial), lapic100="timer armed at ~100Hz" in log)
    if run["status"] != "PASS":
        assert "memory allocation of 8000000 bytes failed" in log
        run["failure"] = "pilot sample buffer exceeded 256 KiB static heap"
        return run
    assert run["lapic100"] and "[VORTEX] wallpaper decode ok" in log
    if "[M4] hr03" in log:
        run["playback_legacy_new_ns"] = list(map(int, re.search(r"hr03 (\d+) Some\((\d+)\)", log).groups()))
        assert "[M4] cleanup" in log
        return run
    if "HR done terminated" in log:
        assert "reason=signal(SIGKILL) code=137" in log
        run["child_exit"] = 137
        return run
    assert "HR done" in log and "HR FAIL" not in log
    run["info"] = re.search(r"HR info (.+)", log)[1]
    assert f'resolution_ns: {boot[4]} ' in run["info"]
    run["cost"] = {}
    for name, total, stats in re.findall(r"HR cost (\w+) (\d+) (\[.*?\])", log):
        run["cost"][name] = dict(cycles=json.loads(stats), dense_cycles=int(total)/32768,
                                 reads_s=round(hz*32768/int(total)))
    run["internal"] = {mode: json.loads(stats) for mode, stats in re.findall(
        r"\[HA\] bench 1 0 (\w+) [^\n]*?(\[.*?\])", log)}
    comps, cycles, back, equal, low, mid, high = numbers(re.search(r"HR inc (.+)", log)[1])
    assert not back and (comps >= 1000000 or boot[3] == "ticks")
    run["increments"] = dict(reads=comps+1, positive=comps-equal, equal=equal, backward=back,
                             min_positive=low, median=mid, max=high, cycles_per_read=cycles/(comps+1))
    run["file_ipc_cpu_ns_utc_s"] = numbers(re.search(r"HR examples (.+)", log)[1])
    readers = []
    for line in re.findall(r"HR reader (.+)", log):
        cpu, first, last, start, end, ties, back, *stats = numbers(line)
        assert cpu == first == last and not back and len(stats) == 6
        readers.append(dict(cpu=cpu, start=start, end=end, equal=ties, backward=back,
                            cycles=stats, reads_s=round(hz*32768/(end-start))))
    if label != "ordinary":
        assert sorted(row["cpu"] for row in readers) == list(range(count))
        span = max(row["end"] for row in readers)-min(row["start"] for row in readers)
        rates = [row["reads_s"] for row in readers]
        run.update(readers=readers, aggregate_s=round(count*32768*hz/span), fairness=min(rates)/max(rates))
        if boot[3] == "tsc":
            fault, moves, latency, advances, last, pm = numbers(re.search(r"HR recovered (.+)", log)[1])
            assert advances and last <= pm+20000000
            run["recovery"] = dict(fault=fault, moves=moves, observed_cycles=latency,
                                   advances=advances, last=last, reference=pm, generation=1)
            if count > 1:
                monitor = numbers(re.search(r"HR monitor (.+)", log)[1])
                assert monitor[1] == 1 and moves == 160
                run["monitor"] = monitor
    waits = {}
    for line in re.findall(r"HR wait (.+)", log):
        kind, us, ms, elapsed, legacy = numbers(line)
        encoded = us if kind == 0 else ms*1000
        key = ["sleep", "poll", "receive"][kind] + str(us)
        row = waits.setdefault(key, dict(encoded_us=encoded, elapsed_ns=[], legacy_ms=[]))
        row["elapsed_ns"].append(elapsed)
        row["legacy_ms"].append(legacy)
    assert len(waits) == 24
    for key, row in waits.items():
        times = sorted(row["elapsed_ns"])
        assert len(times) == 5
        row["overshoot_ns"] = [value-numbers(key)[0]*1000 for value in (times[0], times[2], times[-1])]
    run["waits"] = waits
    return run


runs = {path.parent.name: analyze(path) for path in sorted(root.glob("*/results.json"))}
tests = {}
for suite in ["legacy", "unit", "recovery", "smp", "ipc", "media", "video", "sdk", "signal", "syscall"]:
    log = (root / (suite+".log")).read_text()
    tests[suite] = sum(map(int, re.findall(r"test result: ok. (\d+) passed; 0 failed", log)))
    assert tests[suite] and "test result: FAILED" not in log
assert "Ran 2 tests" in (root / "detector.log").read_text() and "OK" in (root / "detector.log").read_text()
tests["detector"] = 2
report = dict(milestone="SUNLIGHT-TIME-HR-03", profile="release", evidence=str(root),
              tests=tests, host_pass=sum(tests.values()), runs=runs,
              hashes={path.name: digest(path) for path in root.iterdir()
                      if path.suffix in (".elf", ".iso") or path.name in ("child", "clock", "jump", "life")},
              stats="cycles min median p95 p99 p99.9 max; cost 8192, readers 4096; dense 32768 each",
              internal="HR02C cycles min median p90 p95 p99 p99.9 max (32768)",
              waits="suffix requested us; overshoot min median max vs request; 5 samples")
(root / "parsed.json").write_text(json.dumps(report, indent=2)+"\n")
