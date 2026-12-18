import hashlib
import json
import math
import re
from pathlib import Path

root = Path("target/time-hr-04")


def distribution(samples):
    data = sorted(samples)
    if not data:
        return None
    return [len(data), data[0], *[data[math.ceil(len(data)*fraction)-1]
            for fraction in (.5, .95, .99)], data[-1]]


def parse(path):
    report = json.loads(path.read_text())
    serial = path.with_name("serial.log").read_text(errors="replace")
    result = {key: report.get(key) for key in
              ("status", "error", "accelerator", "cpus", "desktop", "iso_sha256", "probe_sha256", "load")}
    result["firmware"] = "Q35 OVMF" if "ovmf" in path.parent.name else "PC BIOS"
    result["source"] = re.findall(r"HR start (\w+) (\d+)", serial)
    result["final"] = re.findall(r"HR done (\w+)", serial)
    result["batches"] = re.findall(r"HR batch (.*)", serial)
    result["killed"] = re.findall(r"HR killed (\d+)", serial)
    stats = re.search(r"HR stats (\[.*?\]) (\d+)", serial)
    if stats:
        values = json.loads(stats[1])
        result["counters"] = values
        result["remaining"] = int(stats[2])
        assert values[0] == values[1]+values[2] and not int(stats[2])
    rows = [list(map(int, match.split())) for match in re.findall(r"HR wait ([0-9 ]+)",serial)
            if len(match.split()) == 9]
    result["waits"] = len(rows)
    result["duplicates"] = len(rows)-len({tuple(row[:2]) for row in rows})
    result["early"] = sum(row[-1]<row[3] or 0<row[5]<row[3] for row in rows)
    if report["status"] != "PASS":
        return result
    assert len(rows)==60 and not result["duplicates"] and not result["early"],path
    for index,us,start,end,reg,detection,ready,running,returned in rows:
        assert end-start==1000*us
        if detection:
            assert start<=reg<=detection<=ready<=returned
            assert not running or ready<=running<=returned
    result["elapsed_ns"] = {us:distribution(row[-1]-row[2] for row in rows if row[1]==us)
                            for us in sorted({row[1] for row in rows})}
    result["overshoot_ns"] = distribution(row[-1]-row[3] for row in rows)
    result["ready_to_running_ns"] = distribution(row[7]-row[6] for row in rows if row[7])
    result["detection_lag_ns"] = distribution(row[5]-row[3] for row in rows if row[5])
    frames = {}
    for match in re.findall(r"HR frame ([0-9 ]+)",serial):
        if len(match.split())!=7:
            continue
        rate,scale,mode,index,epoch,start,end=map(int,match.split())
        step=1000000000*scale
        ideal=epoch+(index+1)*step//rate
        group=frames.setdefault(f"{rate}/{scale}:{mode}",[])
        group.append((index,end-epoch,ideal-epoch,end-ideal,end-(ideal if mode==2 else start+step//rate),
                      int(end>=epoch+(index+2)*step//rate),int(start>=ideal)))
    result["periodic"]={}
    for key,group in frames.items():
        assert [row[0] for row in group]==list(range(120 if key.startswith("60/") else 12)),(path,key)
        result["periodic"][key]=dict(actual_ns=group[-1][1],ideal_ns=group[-1][2],drift_ns=group[-1][3],
            overshoot_ns=distribution(row[4] for row in group),missed=sum(row[5] for row in group),
            already_due=sum(row[6] for row in group))
    return result


runs={path.parent.name:parse(path) for path in sorted(root.glob("*/results.json"))}
tests={path.stem:sum(map(int,re.findall(r"test result: ok. (\d+) passed",path.read_text())))
       for path in root.glob("*.log") if "test result:" in path.read_text()}
if "Ran 2 tests" in (root/"detector.log").read_text() and "OK" in (root/"detector.log").read_text():
    tests["detector"]=2
report=dict(milestone="SUNLIGHT-TIME-HR-04",capacity=512,queue_bytes=29712,budget=32,
    timer="periodic LAPIC 100 Hz",distribution=["n","min","median","p95","p99","max"],
    stats=["registered","expired","cancelled","peak","insert_cycles","cancel_cycles",
           "service_cycles","service_count","max_service_cycles","pending","lock_cycles",
           "lock_count","cpu_mask","reserved","reserved","reserved"],
    host=tests,host_pass=sum(tests.values()),runs=runs,
    elf={path.name:hashlib.sha256(path.read_bytes()).hexdigest() for path in root.glob("*.elf")})
(root/"parsed.json").write_text(json.dumps(report,indent=2)+"\n")
for name,result in runs.items():
    print(name,result["status"],result["source"],result["waits"],result.get("counters",[])[:4],result["error"])
