"""Reconcile 04B serial evidence. Run from repository root after guests exit."""
import collections
import json
import math
import re
from pathlib import Path

root = Path("target/time-hr-04b")
report = dict(milestone="SUNLIGHT-TIME-HR-04B", status="PASS", hr04="PASS",
              hr05="READY_FOR_ISOLATED_INTEGRATION", hardware_events_active=False,
              production_changes=False, independent_followup="SUNLIGHT-VFS-LEASE-01",
              ranks=["n", "median", "p95", "p99", "max"],
              previous_04a=dict(host=415, registrations=12680, expired=12497, cancelled=183,
                                outstanding=0, mixed=20480, cycles=200, resumes=719),
              capacity=dict(leases=64, bios=27, ovmf=28, heap=512, budget=32), runs={})


def dist(values):
    values = sorted(values)
    if not values:
        return []
    return [len(values)] + [values[math.ceil(q*len(values))-1] for q in (.5,.95,.99,1)]


def groups(log):
    pids=set(map(int,re.findall(r'B group (\d+)',log)))
    assert len(pids)==8
    members=collections.defaultdict(list)
    traces=collections.defaultdict(list)
    generations=set()
    remote=0
    for raw in re.findall(r'B event group \d+ (\[.*?\])',log):
        row=json.loads(raw)
        event,cpu,pid,tid,slot,inc,vm,g,t,q,depth=row
        traces[inc].append(row)
        if event==1:
            assert pid in pids and g not in generations
            members[pid].append(inc)
            generations.add(g)
    assert len(traces)==len(generations)==24
    for trace in traces.values():
        assert [x[0] for x in trace]==[1,6,2,7]
        register,kill,cancel,reap=trace
        assert register[2:8]==cancel[2:8] and reap[9]==255
        assert all(x[3:6]==register[3:6] for x in trace)
        remote+=register[1]!=kill[1]
    for pid in pids:
        assert len(members[pid])==3
        assert sum(traces[i][0][3]==pid for i in members[pid])==1
    return dict(groups=len(pids),reaped=len(traces),cancelled=len(generations),remote=remote)


def events(log):
    counts = collections.Counter()
    pending, occupied, terminal, dead = {}, {}, {}, set()
    seen, reaped = set(), set()
    children = {int(pid):int(kind) for kind,pid in re.findall(r'B kill (\d+) (\d+)',log)}
    assert len(children)==32
    arrival = [int(cpu) for cpu in re.findall(r'A child (\d+) ',log)]
    assert len(arrival)==34
    barrier = dict(zip(children,arrival))
    last, index = {}, 0
    for label,seq,raw in re.findall(r'B event (\w+) (\d+) (\[.*?\])',log):
        if int(seq)==0:
            assert not pending
            index=0
        assert int(seq)==index
        index+=1
        e,cpu,pid,tid,slot,inc,vm,g,t,q,depth=json.loads(raw)
        key=(tid,slot,inc)
        assert key not in reaped
        if slot in last and last[slot]!=key:
            assert last[slot] in reaped
            counts['reuse']+=1
        last[slot]=key
        if e==1:
            assert key not in dead and key not in terminal and slot not in occupied and g not in seen
            seen.add(g)
            pending[g]=(key,vm,pid,t,cpu)
            occupied[slot]=g
            counts['registered']+=1
            if tid in children and children[tid]==3:
                counts['repeat_phase_waits']+=1
        elif e in (2,3):
            old,oldvm,owner,target,origin=pending.pop(g)
            assert (old,oldvm,owner)==(key,vm,pid) and occupied.pop(slot)==g
            if e==3:
                assert t>=target and key not in dead
                counts['expired']+=1
            elif key in dead:
                counts['killed_pending']+=1
                counts['remote_pending']+=origin!=cpu
            else:
                counts['interrupted']+=1
            terminal[key]=(e,origin,False)
        elif e in (4,5):
            reason,origin,dispatched=terminal.pop(key)
            assert key not in dead
            if e==4:
                assert reason==3 and not dispatched
                terminal[key]=(reason,origin,True)
            else:
                counts['consumed']+=1
        elif e==6:
            assert key not in dead
            dead.add(key)
            if tid in children and children[tid]==0:
                assert slot not in occupied and key not in terminal
                counts['before_registration']+=1
                counts['remote_barrier']+=barrier[tid]!=cpu
            if key in terminal:
                reason,origin,dispatched=terminal[key]
                assert reason==3
                counts['after_dispatch' if dispatched else 'before_dispatch']+=1
                counts['queued_at_kill']+=q!=255
                counts['remote_expired']+=origin!=cpu
        else:
            assert e==7 and key in dead and slot not in occupied and q==255
            reaped.add(key)
        assert depth==len(pending)
    assert not pending and dead==reaped and len(dead)==46
    assert len({inc for tid,slot,inc in dead})==46
    assert set(children)<={tid for tid,slot,inc in dead}
    assert counts['consumed']+counts['before_dispatch']+counts['after_dispatch']==counts['expired']+counts['interrupted']
    assert counts['registered']==counts['expired']+counts['interrupted']+counts['killed_pending']
    assert counts['interrupted']==4
    counts['reaped']=len(dead)
    counts['child_cycles']=len(children)
    counts['distinct_child_slots']=len({slot for tid,slot,inc in dead if tid in children})
    return counts


def irq(rows,hz):
    def ns(values):
        return dist(round(v*1e9/hz) for v in values if v is not None)
    data={name:ns(r[b]-r[a] for r in rows) for name,a,b in [
        ("body",0,17),("stamp",1,2),("account",2,3),("validation",3,4),
        ("maintenance",4,5),("lock_wait",6,7),("lock_hold",7,18),
        ("tick",7,16),("service",15,10),("tail",18,17)]}
    for name,i in [('wake',13),('pop',19),('placement',20),('root_trace',21),('flush',24)]:
        data[name]=ns(r[i] for r in rows)
    data['runnable_count']=dist(r[22] for r in rows if r[22] is not None)
    data['running_count']=dist(r[23] for r in rows if r[23] is not None)
    return data


def measurements(log):
    hz=int(re.search(r'HR start \w+ (\d+)',log)[1])
    extra={int(i):json.loads(raw) for i,raw in re.findall(r'B irq (\d+) (\[.*?\])',log)}
    rows={}
    for i,raw in re.findall(r'A irq (\d+) (\[.*)',log):
        # Old one-line records may end partway through the final field.
        if raw.endswith(']'):
            row=json.loads(raw)+extra.get(int(i),[])
        else:
            row=json.loads(raw.rsplit(',',1)[0]+']')
            row.extend([None]*(25-len(row)))
        rows[int(i)]=row
    assert all(len(r)==25 for r in rows.values())
    groups=collections.defaultdict(list)
    for r in rows.values():
        groups[str(r[12]) if r[12] else ('future' if r[8] else 'empty')].append(r)
    phases={}
    for name,begin,end in re.findall(r'A phase (\w+) (\d+) (\d+)',log):
        subset=[rows[i] for i in range(int(begin),int(end))]
        values=collections.defaultdict(list)
        for raw in re.findall(rf'A sample {name} (\[.*?\])',log):
            start,target,reg,detect,ready,dispatch,returned=json.loads(raw)
            assert returned>=target and (not detect or detect>=target)
            values['overshoot'].append(returned-target)
            if detect:
                values['detection'].append(detect-target)
                values['ready'].append(ready-detect)
            if dispatch:
                values['dispatch'].append(dispatch-ready)
                values['return'].append(returned-dispatch)
        assert len(values['overshoot'])==(0 if name=='empty' else 40)
        phases[name]=dict(samples={k:dist(v) for k,v in values.items()},
                          irq=irq(subset,hz),max_depth=max(r[8] for r in subset))
    return dict(hz=hz,phases=phases,truncated=sum(None in r for r in rows.values()),groups={k:irq(v,hz) for k,v in groups.items()})


for path in sorted(root.glob('*/results.json')):
    name=path.parent.name
    meta=json.loads(path.read_text())
    logpath=path.parent/'serial.log'
    log=logpath.read_text(errors='replace') if logpath.exists() else ''
    run=report['runs'][name]={k:meta[k] for k in ('status','error','desktop','iso_sha256','probe_sha256','load') if k in meta}
    run['launch']=bool(re.search(r'\[EXEC\] /mnt/VIDEO\.ELF fg pid=',log))
    run['lapic_100hz']='LAPIC timer armed at ~100Hz' in log
    run['mode']=re.findall(r'HR (?:start|done) (\w+)',log)
    run['lifecycle_attempts_completed']=log.count('B kill ')
    run['recovery']=[list(map(int,row.split())) for row in re.findall(r'B recovery ([\d ]+)',log)]
    if meta['status']!='PASS':
        continue
    for a,b,c in re.findall(r'A resources (?:start|end) (\[.*?\]) (\[.*?\]) (\d+)',log):
        resources,stats=json.loads(a),json.loads(b)
        assert stats[0]==stats[1]+stats[2] and int(c)==resources[-1]==0
        run.setdefault('resources',[]).append(resources)
        run['totals']=stats[:3]
    if 'B event group' in log:
        run['group_exit']=groups(log)
    elif 'B event' in log:
        run['events']=events(log)
        assert run['events']['registered']==run['totals'][0]
        assert log.count('B return ')==12
        assert len(run['recovery'])==2
        for pid,op,before,cut,after,remaining in run['recovery']:
            assert remaining==4
            if op and before==0:
                assert after==1
        assert log.count('Err(Interrupted)')==4
        for target,returned in re.findall(r'B return \d+ (\d+) (\d+) Ok',log):
            assert int(returned)>=int(target)
    if 'load' in name or 'irq' in name:
        run['ns']=measurements(log)
        run['admitted']=[int(n) for n in re.findall(r'A batch \d+ (\d+)',log)]
        run['load_ops']=[[int(k),int(n)] for k,n in re.findall(r'A load (\d+) (\d+)',log)]
        run['workers_per_phase']=[] if 'irq' in name else 5 if name.startswith(('fixed','split')) else [0,0,1,1,1,1,2,5,1]
        if run['workers_per_phase']==5:
            assert len(run['load_ops'])==45
    run['samples']=log.count('HR wait ')
    for row in re.findall(r'HR wait ([\d ]+)',log):
        values=list(map(int,row.split()))
        assert values[-1]>=values[3]

report['host']={name:sum(map(int,re.findall(r'test result: ok. (\d+) passed',(root/(name+'.log')).read_text())))
                for name in 'legacy unit recovery smp signal syscall queue admission video ipc media sdk quantum boundaries'.split()}
report['host']['detector']=2 if 'OK' in (root/'detector.log').read_text() else 0
report['host_pass']=sum(report['host'].values())
runs=report['runs']
report['events']=sum((collections.Counter(r['events']) for r in runs.values() if 'events' in r),collections.Counter())
report['events'].pop('distinct_child_slots',None)
report['kvm_totals']=list(map(sum,zip(*(r['totals'] for name,r in runs.items() if not name.startswith('tcg') and 'totals' in r))))
report['fault_publications']=[name for name,r in runs.items() if r['status']=='PASS' and r['recovery'] and r['recovery'][-1][2:5]==[0,0,1]]
report['tcg_original']='target/time-hr-04a/tcg2/results.json'
original=json.loads(Path(report['tcg_original']).read_text())
assert all(original[k]==runs['tcgexact2'][k] for k in ('iso_sha256','probe_sha256'))
report['tcg_classification']='Intermittent pre-EXEC launch failure, exact replay and matched ordinary control succeeded'
report['totals_order']=['registrations','expirations','cancellations']
report['remaining_limits']=['Guest elapsed time includes host stalls','No physical qualification','VFS admission separate']
report['group_exit']=sum((collections.Counter(r['group_exit']) for r in runs.values() if 'group_exit' in r),collections.Counter())
report['failures']={
    'fault4':'transient empty-heap barrier missed during re-registration',
    'freeze4':'transient empty-heap barrier missed during re-registration',
    'matchload2':'invalid legacy tv_nsec in parking fixture',
    'matchload4':'invalid legacy tv_nsec in parking fixture',
    'retryfault4':'reserved replay prefix selected absent input before launch'}
assert {name for name,r in runs.items() if r['status']!='PASS'}==set(report['failures'])
assert set(report['fault_publications'])=={'fault2','freeze2','solofault4','solofreeze4'}
assert report['host_pass']==423
assert report['kvm_totals']==[3843,3306,537]
for name in ['splitload2','splitload4','irqovmf2','irqovmf4']:
    assert runs[name]['ns']['truncated']==0
    assert runs[name]['mode']==['HighResolution']*2
for name,r in runs.items():
    if r['status']=='PASS':
        assert r['lapic_100hz'] and r['launch']
        if 'resources' in r:
            start,end=r['resources']
            assert start[1:3]==end[1:3] and start[5]==end[5]
print(json.dumps(report,indent=2))
