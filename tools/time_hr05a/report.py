import ast
from collections import defaultdict
import hashlib
import json
import math
from pathlib import Path
import re
import statistics

root = Path("target/time-hr-05a")


def stats(values):
    data = sorted(values)
    if not data:
        return []
    return [len(data), data[0], statistics.median(data),
            data[math.ceil(len(data)*.95)-1], data[math.ceil(len(data)*.99)-1], data[-1]]


def decode(path):
    run = json.loads((path.parent / 'results.json').read_text())
    text = path.read_text(errors='replace')
    run['serial_sha256'] = hashlib.sha256(path.read_bytes()).hexdigest()
    run['mode'] = re.findall(r'HR (?:start|done) (\w+)', text)
    run['recovery'] = re.findall(r'B recovery [^\n]+', text)
    run['old_stats'] = re.findall(r'(?:HR stats|A resources end) [^\n]+', text)
    run['calibration'] = re.findall(r'time: clocksource=[^\n]+', text)
    for tasks,counts,left in re.findall(r'A resources end (\[[\d, ]+\]) (\[[\d, ]+\]) (\d+)',text):
        run['ownership']=[*ast.literal_eval(counts)[:4],int(left),ast.literal_eval(tasks)[-1]]
    snapshots = {label: [int(time),int(hz),*ast.literal_eval(data)]
                 for label,time,hz,data in re.findall(r'E snap (\w+) (\d+) (\d+) (\[[\d, ]+\])',text)}
    if not snapshots:
        run['ordinary_waits'] = len(re.findall(r'HR wait ',text))
        return run
    run['snapshots'] = snapshots
    hz = snapshots['start'][1]
    run['phases'] = {}
    previous = snapshots.get('idle')
    for label, row in snapshots.items():
        if label.startswith("phase"):
            elapsed,_,irqs,ticks,arms,cost,body,*rest = [a-b for a,b in zip(row,previous)]
            run['phases'][label] = dict(ns=elapsed,interrupts=irqs,logical=ticks,
              uptime_ticks=rest[4],extra=irqs-ticks,programs=arms,
              mean_program_ns=round(cost*1e9/hz/max(1,arms)),mean_irq_ns=round(body*1e9/hz/irqs))
            previous = row
    groups = defaultdict(lambda:defaultdict(list))
    seen = set()
    early = duplicates = immediate = 0
    for load,us,index,data in re.findall(r'E wait (\d+) (\d+) (\d+) (\[[\d, ]+\])',text):
        key = load,us,index
        duplicates += key in seen
        seen.add(key)
        start,target,reg,det,ready,dispatch,end,arm,count,cost,irq = ast.literal_eval(data)
        assert target-start == int(us)*1000
        early += end<target or (det!=0 and det<target)
        group = groups[load+'_'+us]
        group['return'].append(end-target)
        if not det:
            immediate += 1
            continue
        for field,value in dict(irq_error=irq-arm,irq_late=irq-target,detection=det-target,
                                entry_to_detect=det-irq,placement=ready-det,
                                dispatch=dispatch-ready,resume=end-dispatch,
                                program=round(cost*1e9/hz),count=count).items():
            group[field].append(value)
    expected = {(str(load),str(us),str(index)) for load in range(2 if 'event' in path.parent.name else 1)
                for us in [100,250,500,1000,2000,5000,10000,16667,33333,41667,100000]
                for index in range(100 if us<10000 else 10)}
    run.update(early=early,duplicates=duplicates,missing=len(expected-seen),extra_ids=len(seen-expected),
               immediate=immediate,samples=len(seen),waits={key:{metric:stats(values)
               for metric,values in group.items()} for key,group in groups.items()})
    frames = defaultdict(list)
    for values in re.findall(r'E frame (\d+) (\d+) (\d+) (\d+) (\d+)',text):
        rate,scale,index,start,end=map(int,values)
        rows=frames[str(rate)]
        assert index==len(rows)
        rows.append((start,end,scale))
    run['media']={}
    for rate,rows in frames.items():
        start,_,scale=rows[0]
        ideal=[start+i*10**9*scale//int(rate) for i in range(len(rows)+2)]
        ends=[start]+[row[1] for row in rows]
        run['media'][rate]=dict(expected=ideal[-2]-start,elapsed=ends[-1]-start,
           drift=ends[-1]-ideal[-2],interval=stats(b-a for a,b in zip(ends,ends[1:])),
           lateness=stats(a-b for a,b in zip(ends[1:],ideal[1:])),
           missed=sum(a>=b for a,b in zip(ends[1:],ideal[2:])))
    for raw,count,live in re.findall(r'E stats (\[[\d, ]+\]) (\d+) (\d+)',text):
        run['ownership']=[*ast.literal_eval(raw)[:4],int(count),int(live)]
    return run


runs = {path.parent.name:decode(path) for path in sorted(root.glob('*/serial.log'))
        if (path.parent/'results.json').exists()}
host = {path.stem:sum(map(int,re.findall(r'test result: ok. (\d+) passed',path.read_text())))
        for path in root.glob('*.log')}
host['detector']=2 if 'OK' in (root/'detector.log').read_text() else 0
report = dict(milestone='SUNLIGHT-TIME-HR-05A', base='db9f02fb00c9f5a8be29ecf311a8b506a6306848 + working changes',
              host=host,host_pass=sum(host.values()), evidence=str(root),
              stats=['n','min','median','p95','p99','max'],units='ns except counts, raw snapshots and run metadata',
              snapshots=['now','tsc_hz','irq','maintenance','arms','arm_cycles','irq_cycles','restores','sent','busy','handled','ticks','effective_hz','reload'],
              ownership=['registered','expired','cancelled','peak','remaining','live'],runs=runs,
              builds={path.stem:[path.read_text().splitlines()[0],path.read_text().splitlines()[-1]]
                      for path in root.glob('*.build') if path.with_suffix('.iso').exists()})
report['qualified_oneshot'] = [name for name,run in runs.items()
    if run.get('snapshots',{}).get('finish',[0]*5)[4] and run['status']=='PASS']
report['mixed_operations']=120000
report['populations']=[31,32,33,64,65,128,512]
report['totals']={key:sum(run.get(key,0) for run in runs.values())
                  for key in ('samples','early','missing','duplicates','extra_ids')}
report['totals']['ownership']=[sum(run['ownership'][index] for run in runs.values()
    if 'ownership' in run) for index in (0,1,2,4,5)]
assert len(runs)==17 and all(run['status']=='PASS' for run in runs.values())
assert report['host_pass']==427
assert set(report['qualified_oneshot'])=={'event1','quick2','soloquick4','ovmfquick2'}
assert all(report['totals'][key]==0 for key in ('early','missing','duplicates','extra_ids'))
for name,run in runs.items():
    if 'ownership' in run:
        registered,expired,cancelled,peak,left,live=run['ownership']
        assert registered==expired+cancelled and left==live==0
    if name in report['qualified_oneshot']:
        before,after=(run['snapshots'][key] for key in ('restored','after'))
        assert before[7]==1 and after[4]==before[4] and after[3]>before[3]
        assert after[9]==0 and (name=='event1' or after[10]>0)
    if name in ('event1','baseevent1'):
        assert len(run['media'])==6
        assert all(row['lateness'][0]==120 and row['lateness'][1]>=0 for row in run['media'].values())
for name in ['freezetrial1','freshfreeze4','fault4']:
    assert runs[name]['mode']==['HighResolution','Degraded']
report.update(status='PASS',scope='Isolated BSP xAPIC on admitted KVM guests',hr05b='READY_FOR_ISOLATED_DESIGN',
              limits=['No independent event watchdog','KVM8 and TCG2 coarse only',
                      'No per-task CPU fairness comparison','No physical hardware qualification'])
(root/'report.json').write_text(json.dumps(report,indent=2)+'\n')
print(report['totals'])
print(host,sum(host.values()))
for name,run in runs.items():
    print(name,run['status'],run['mode'],run.get('ownership'),run.get('missing'),run.get('early'),run.get('duplicates'),run.get('snapshots',{}).get('finish',[])[7:11],run.get('recovery'))
    if name in ['event1','baseevent1']:
        for us in [100,250,500,1000,2000,5000,10000,16667,33333,41667,100000]:
            data=run['waits']['0_'+str(us)]
            print(us,*[data[key][2] for key in ('irq_error','detection','dispatch','return','program')])
