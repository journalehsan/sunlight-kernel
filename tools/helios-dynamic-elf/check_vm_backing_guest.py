"""Check native QT-29 serial evidence and the recorded QEMU process status."""
import argparse
import ast
import hashlib
import json
from pathlib import Path
import re


def check(root, cpus):
    path = root / f"normal{cpus}.log"
    data = path.read_bytes()
    log = data.decode(errors="replace")
    command = json.loads((root / f"cmd{cpus}.json").read_text())
    assert command[command.index("-smp") + 1] == str(cpus)
    assert json.loads((root / f"exit{cpus}.json").read_text()) == 0
    maps = re.findall(r"\[QT29\] map id=(\d+) vm=(\d+) base=(0x\w+) offset=0 frames=\[([^\]]+)\] ro_user_nx=true", log)
    assert len(maps) == len({row[1] for row in maps}) == 3
    assert maps[0][3] == maps[1][3]
    generations = [re.findall(r"PhysAddr\((0x[0-9a-f]+)\)", row[3]) for row in maps]
    assert all(len(set(batch)) == len(batch) == 5 for batch in generations)
    assert set(generations[0]).isdisjoint(generations[2])
    assert "[QT29] rollback verified installed=2 pages=5 base=" + maps[0][2] in log
    checks = ["original bytes and surviving split verified; writable destinations rejected",
              "exec original exact after retirement", "exit replacement exact after retirement"]
    slots = re.findall(r"\[QT27-PAGES\] (acquire|release) object=Some\((\d+)\) slots=(\[[^\]]+\])", log)
    assert len(slots) == 6 and slots[0] == slots[1] and slots[2][1] != slots[0][1]
    assert set(ast.literal_eval(slots[0][2])).isdisjoint(ast.literal_eval(slots[2][2]))
    assert sorted(row[1:] for row in slots if row[0] == "acquire") == sorted(row[1:] for row in slots if row[0] == "release")
    for (request, vm, _, frames), marker in zip(maps, checks):
        events = re.findall(r"\[QT27-VFS\] reg=(.*?) caller=(.*?) id=" + request + r" op=(32|33) errno=0 accepted=true holds=(\d+)", log)
        assert len(events) == 2 and events[0][:2] == events[1][:2]
        assert [event[2] for event in events] == ["32", "33"]
        assert "address_space_generation: " + vm + " }" in events[0][1]
        assert log.index(f"[QT28] retain id={request} frames=[{frames}]") < log.index(f"[QT29] map id={request} ")
        release = log.index(f"[QT28] release id={request} frames=[{frames}]")
        assert log.index("[QT29] " + marker) < release < log.index(f"id={request} op=33 errno=0 accepted=true")
    assert re.findall(r"\[QT28\] .* refs=(\d+)", log) == ["5", "10", "15", "10", "5", "0"]
    assert re.findall(r"op=33 errno=0 accepted=true holds=(\d+)", log) == ["2", "1", "0"]
    assert re.findall(r"\[QT27-CLOSE\] resources=(\([^)]*\))", log)[-1] == "(622, 3, 3)"
    for marker in ("[QT29] replacement exec image entered", "[QT29] both application images reaped",
                   "[QT29] final obligations=0 mapped_regions=0 pmm_refs=0 child_owned_frames=[0,0]",
                   "pre-S5 descriptions=0 refs=0", "settlement confirmed before ACPI S5", "[ACPI] Writing S5"):
        assert marker in log
    assert set(re.findall(r"\[VFS-SHUTDOWN\] released lease=(\d+)", log)) == {"1", "2"}
    assert set(re.findall(r"pre-S5 parent=(\d+) status=Vacant .*unresolved=false", log)) == {"1", "2"}
    return dict(vcpus=cpus, status="PASS", serial=str(path), serial_sha256=hashlib.sha256(data).hexdigest(),
                qemu_exit=0, mappings=[dict(request=int(row[0]), vm=int(row[1]), base=row[2], frames=batch)
                                      for row, batch in zip(maps, generations)])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("cpus", type=int, choices=(1, 2, 4), nargs="+")
    args = parser.parse_args()
    print(json.dumps([check(args.directory, cpus) for cpus in args.cpus], indent=2))
