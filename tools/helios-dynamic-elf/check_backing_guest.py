"""Check QT-27 serial evidence. QEMU process status is recorded separately."""
import argparse
import ast
from collections import Counter
from pathlib import Path
import re


def physical(log, events, slots):
    records = re.findall(r"\[QT28\] (retain|release) id=(\d+) frames=\[([^\]]+)\] refs=(\d+)", log)
    assert [row[0] for row in records] == ["retain"] * 3 + ["release"] * 3
    assert [int(row[3]) for row in records] == [5, 10, 15, 10, 5, 0]
    frames = [tuple(int(number, 16) for number in re.findall(r"PhysAddr\((0x[0-9a-f]+)\)", row[2]))
              for row in records]
    assert all(len(set(batch)) == len(batch) == 5 and all(frame % 4096 == 0 for frame in batch)
               for batch in frames)
    assert frames[0] == frames[1] and set(frames[0]).isdisjoint(frames[2])
    assert frames[:3] == frames[3:]
    assert records[0][1] != records[1][1]
    assert [row[1] for row in records] == [row[2] for row in events]
    assert [row[4] for row in events] == ["1", "2", "3", "2", "1", "0"]
    assert slots[:3] == [("acquire", inode, pages) for _, inode, pages in slots[3:]]
    assert slots[0] == slots[1] and slots[0][1] != slots[2][1]
    assert set(ast.literal_eval(slots[0][2])).isdisjoint(ast.literal_eval(slots[2][2]))
    assert log.index("[QT27] closed and retired") < log.index("[QT28] release")
    for event, slot_match in zip(records[3:], re.finditer(r"\[QT27-PAGES\] release", log)):
        assert log.index(f"[QT28] release id={event[1]} ") < slot_match.start()


def check(log, case):
    events = re.findall(r"\[QT27-VFS\] reg=(.*?) caller=(.*?) id=(\d+) op=(32|33) errno=0 accepted=true holds=(\d+)", log)
    acquire = [(reg, caller, request) for reg, caller, request, op, _ in events if op == "32"]
    release = [(reg, caller, request) for reg, caller, request, op, _ in events if op == "33"]
    assert acquire and len(set(acquire)) == len(acquire)
    if case == "withdraw":
        assert len(acquire) == 1 and not release
        for marker in ("registration retired obligations=1", "service endpoint withdrawn with hold retained",
                       "shutdown rejected with unresolved backing"):
            assert marker in log, marker
        assert "[ACPI] Writing S5" not in log
        return
    if case == "capacity":
        before, after = log.split("[QT27] rejected record 33")
        assert before.count("op=32 errno=0 accepted=true") == 32
        assert "[QT27] four delayed acknowledgements accepted" in after
        assert after.count("op=32 errno=0 accepted=true") == 2
        release.extend(acquire[:4])
    assert Counter(acquire) == Counter(release) and events[-1][-1] == "0"
    slots = re.findall(r"\[QT27-PAGES\] (acquire|release) object=Some\((\d+)\) slots=(\[[^\]]+\])", log)
    assert len(slots) == 2 * len(acquire)
    if case == "physical":
        physical(log, events, slots)
    else:
        assert len({(inode, pages) for _, inode, pages in slots}) == 1
    assert len(set(ast.literal_eval(slots[0][2]))) == 5
    counts = re.findall(r"\[QT27-CLOSE\] resources=(\([^\)]+\))", log)
    assert counts[-1] == "(622, 3, 3)" and counts[-1] in log.split("[QT27-PAGES]")[0]
    assert log.index("[QT27] closed and retired") < log.rindex("[QT27-PAGES] release")
    if case == "child":
        assert len(acquire) == 2 and acquire[0][1] != acquire[1][1]
        assert log.index("[QT27] child reaped before acquire reply") < log.index("[QT27-VFS]")
    if case == "faults":
        cancelled = re.search(r"cancelled before dispatch id=(\d+)", log)[1]
        assert cancelled not in {request for _, _, request in acquire}
        assert log.count("release copy failure injected") == 1
        assert log.count("mismatched registration and duplicate rejected") == 2
    assert "[VFS-SHUTDOWN] pre-S5 descriptions=0 refs=0" in log
    assert set(re.findall(r"\[VFS-SHUTDOWN\] released lease=(\d+)", log)) == {"1", "2"}
    vacant = re.findall(r"\[VFS-SHUTDOWN\] pre-S5 parent=(\d+) status=Vacant .*unresolved=false", log)
    assert set(vacant) == {"1", "2"} and "[ACPI] Writing S5" in log


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    parser.add_argument("case", choices=("normal", "child", "capacity", "faults", "withdraw", "physical"))
    args = parser.parse_args()
    check(args.log.read_text(errors="replace"), args.case)
    print(f"PASS {args.case} {args.log}")
