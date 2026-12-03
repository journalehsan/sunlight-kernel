"""Check QT-30 release serial records; QEMU exit status is recorded separately."""
import argparse
import json
from pathlib import Path
import re

parser = argparse.ArgumentParser()
parser.add_argument("artifacts", type=Path)
root = parser.parse_args().artifacts
session = (root / "static-exec/serial.log").read_text(errors="replace")
cycle = (root / "cycle.log").read_text(errors="replace")
for suffix, status in (("", 0), (" exit", 0), (" exec", 0), (" store", 139)):
    assert f"exit: /mnt/mapguest /run/runtime-resource{suffix} -> {status}\n" in session
assert "PROTECTION_VIOLATION | CAUSED_BY_WRITE | USER_MODE" in session
assert "Page Fault at 0x300000000" in session
assert "shared-file-map PASS" in session
assert "rollback verified installed=2 pages=5" in cycle
assert "final obligations=0 mapped_regions=0 pmm_refs=0 child_owned_frames=[0,0]" in cycle
views = {}
for match in re.finditer(r"map id=(\d+) vm=(\d+) base=(0x\w+) offset=(\d+) frames=\[(.*?)\] ro_user_nx=true", cycle):
    request, vm, base, offset, batch = match.groups()
    views.setdefault(vm, {})[int(offset)] = re.findall(r"PhysAddr\((0x\w+)\)", batch)
    assert re.search(rf"id={request} op=33 errno=0 accepted=true", cycle)
assert len(views) == 2
for offsets in views.values():
    assert len(offsets[0]) == 5 and offsets[4096] == offsets[0][1:]
old, new = views.values()
assert set(old[0]).isdisjoint(new[0])
for log in (cycle, session):
    assert "pre-S5 descriptions=0 refs=0" in log
    for lease in (1, 2):
        assert f"released lease={lease}" in log
        assert re.search(rf"pre-S5 parent={lease} status=Vacant .*unresolved=false", log)
    assert "[ACPI] Writing S5" in log
assert json.loads((root / "cycle-exit.json").read_text()) == 0
print(json.dumps(views, indent=2))
