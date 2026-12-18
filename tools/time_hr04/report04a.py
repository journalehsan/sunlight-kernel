import collections
import json
import math
import re
from pathlib import Path

root = Path("target/time-hr-04a")
report = dict(milestone="TIME-HR-04A", status="PARTIAL", hr04="PARTIAL", hr05="GATED",
              capacity=dict(vm_workers=32, workers=96, tasks=512, leases_per_registration=64,
                            deadlines=512, interrupt_budget=32, hz=100),
              distribution=["n","min","median","p95","p99","max"], runs={})
def dist(values):
    values = sorted(values)
    if not values:
        return []
    return [len(values)] + [values[max(0,math.ceil(len(values)*q)-1)] for q in (0,.5,.95,.99,1)]

def summary(rows):
    return {label:dist(values) for label,values in rows.items()}

def analyze(path):
    log = (path.parent/"serial.log").read_text(errors="replace")
    meta = json.loads(path.read_text())
    name = path.parent.name
    run = report["runs"][name] = {key:meta.get(key) for key in
        ["status","error","accelerator","cpus","desktop","iso_sha256","probe_sha256","load"]}
    run["firmware"] = "Q35 OVMF" if "ovmf" in name else "PC BIOS"
    run["clock"] = re.findall(r"HR (?:start|done) (\w+)",log)
    run["rejections"] = []
    for line in re.findall(r"HRA vfs stage Capacity .*", log):
        record = {key:int(value) for key,value in re.findall(r"(\w+)=(\d+)",line)}
        record.update(request=record["vm"]+1,owners=record["live"]-record["global"],
                      stack_bytes=2097152 if "group" in name else 131072,
                      tls_bytes=8192, errno="Again",operation="stage_inheritance: Ownership(Capacity)")
        run["rejections"].append(record)
    if name.startswith("re") or name.startswith("ordinary"):
        run["timing_samples"]=len(re.findall("HR wait ",log))
        return
    start = re.search(r"HR start \w+ (\d+)",log)
    if not start:
        return
    hz = run["tsc_hz"] = int(start[1])
    counters = re.findall(r"A resources (\w+) (\[[\d, ]+\]) (\[[\d, ]+\]) (\d+)",log)
    run["resources"] = [[label,json.loads(tasks),json.loads(waits),int(depth)]
                        for label,tasks,waits,depth in counters]
    batches = run["batches"] = []
    for match in re.findall(r"A batch (\d+) (\d+) (\d+) (\d+) (\d+) (\d+)", log):
        requested, admitted, depth, target, registered, fault = map(int,match)
        wakes = [list(map(int,re.findall(r"\d+",line))) for line in
                 re.findall(fr"A wake {target} .*", log)]
        wakes = [row for row in wakes if len(row)==9]
        batches.append(dict(request=requested,admitted=admitted,depth=depth,target=target,
            registered=registered,fault=fault,resumes=len(wakes),early=sum(row[-1]<target for row in wakes),
            duplicates=len(wakes)-len({tuple(row[1:3]) for row in wakes}),
            ready_ns=dist(row[6] for row in wakes),returned_ns=dist(row[-1] for row in wakes)))
    children = re.findall(r"A child (\d+) (\d+) (\d+)",log)
    kills = re.findall(r"A kill (\d+) (\d+) (\d+) (\d+) (\d+) (\d+)",log)
    run["lifecycle"] = dict(children=len(children),kills=len(kills),
        distinct_slots=len({row[1] for row in children}),incarnations=len({row[2] for row in children}),
        different_cpu_observations=sum(child[0]!=kill[2] for child,kill in zip(children,kills)),
        unbalanced=sum(int(row[3])!=int(row[4])+int(row[5]) for row in kills))
    phases = collections.defaultdict(lambda:collections.defaultdict(list))
    for phase,raw in re.findall(r"A sample (\w+) (\[[\d, ]+\])",log):
        begin,target,reg,detect,ready,dispatch,end = json.loads(raw)
        for key,value in dict(registration=reg-begin,overshoot=end-target,
                              detection=detect-target if detect else None,
                              runnable=dispatch-ready if dispatch else None,
                              user=end-dispatch if dispatch else None).items():
            if value is not None:
                phases[phase][key].append(value)
    run["phases_ns"]={phase:summary(rows) for phase,rows in phases.items()}
    run["load_operations"]=re.findall(r"A load (\d+) (\d+)",log)
    irq = collections.defaultdict(lambda:collections.defaultdict(list))
    for raw in re.findall(r"A irq \d+ (\[[\d, ]+\])",log):
        row=json.loads(raw)
        if len(row)!=18:
            continue
        group=str(row[12]) if row[12] else ("future" if row[8] else "empty")
        for label,left,right in [("body",0,17),("entry_eoi_cpu",0,1),("stamp",1,2),
                                 ("account",2,3),("validation",3,4),("timekeeping_poll",4,5),
                                 ("lock",6,7),("deadline",15,10),("tick",7,16),("tail",16,17)]:
            irq[group][label].append(row[right]-row[left])
        irq[group]["wake"].append(row[13])
    run["irq_cycles"]={key:summary(rows) for key,rows in irq.items()}
    if hz:
        run["irq_ns"]={key:{label:[stats[0]]+[round(value*1e9/hz) for value in stats[1:]]
                       for label,stats in rows.items()} for key,rows in run["irq_cycles"].items()}
    run["frames"]={}
    for rate,scale,mode,index,epoch,begin,end in [map(int,row) for row in re.findall(
            r"HR frame (\d+) (\d+) (\d+) (\d+) (\d+) (\d+) (\d+)",log)]:
        ideal=(index+1)*1000000000*scale//rate
        run["frames"][f"{rate}/{scale}:{mode}"]=[index+1,end-epoch,ideal]
        if mode==2:
            assert end>=epoch+ideal

for path in sorted(root.glob("*/results.json")):
    analyze(path)
report["host"]={name:sum(map(int,re.findall(r"test result: ok. (\d+) passed",(root/(name+".log")).read_text())))
                for name in "legacy unit recovery smp signal syscall mixed admission video ipc media sdk".split()}
report["host"]["detector"]=2 if "OK" in (root/"detector.log").read_text() else 0
report["host_pass"]=sum(report["host"].values())
print(json.dumps(report,indent=2))
