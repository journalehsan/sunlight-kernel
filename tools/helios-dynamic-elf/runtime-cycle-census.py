"""Extract QT-18 samples and verify the repeated lifecycle ledger."""
import argparse
import json
import re
from pathlib import Path


def verify(serial):
    sections = serial.split("[RUNTIME-CYCLES] baseline", 1)
    before, runtime = sections
    runtime = runtime.split("[SESSION-CONFIG]", 1)[0]
    assert runtime.count("[RUNTIME-CYCLES] settled") == 100
    assert "[RUNTIME-CYCLES] complete cycles=100" in runtime
    assert "[RUNTIME-CYCLES] failed" not in runtime
    close_records = re.findall(
        r"\[RUNTIME\] close object=Some\((\d+)\) \(inodes,data,index\) "
        r"(\([\d, ]+\)) -> (\([\d, ]+\))", runtime
    )
    operations = re.findall(
        r"\[RUNTIME-CENSUS\] op=(\d+) generation=(\d+) descriptions=(\d+) refs=(\d+)",
        runtime,
    )
    assert len(close_records) == 200 and len(operations) == 300
    assert len({record[0] for record in close_records}) == 200
    descriptor_closes = re.findall(
        r"\[RUNTIME-CENSUS\] close token=\d+ descriptions=(\d+) refs=(\d+)", runtime
    )
    assert descriptor_closes == [(str(count), str(count)) for count in range(4, -1, -1)] * 100
    samples = []
    for index in range(100):
        first, replacement, retirement = operations[index * 3:index * 3 + 3]
        assert first[0] == replacement[0] == "30" and retirement[0] == "31"
        assert replacement[1] == retirement[1]
        assert [first[2:], replacement[2:], retirement[2:]] == [
            ("2", "2"), ("4", "4"), ("5", "5")
        ]
        new_close, old_close = close_records[index * 2:index * 2 + 2]
        assert int(new_close[0]) + 1 == int(replacement[1])
        assert int(old_close[0]) + 1 == int(first[1])
        assert new_close[1:] == ("(624, 13, 5)", "(623, 8, 4)")
        assert old_close[1:] == ("(623, 8, 4)", "(622, 3, 3)")
        if index in (0, 1, 9, 24, 49, 74, 99):
            samples.append({"cycle": index + 1, "first_generation": int(first[1]),
                            "replacement_generation": int(replacement[1]),
                            "after_final_close": [622, 3, 3]})
    pool_pattern = r"\[RUNTIME-POOL\] (map|unmap) base=(0x[0-9a-f]+) pages=(\d+)"
    pool_events = re.findall(pool_pattern, before + runtime)
    pmm_pattern = (
        r"\[RUNTIME-PMM\] (map|unmap) base=(0x[0-9a-f]+) "
        r"owned_before=(\d+) owned_after=(\d+)"
    )
    pmm_events = {(operation, base): int(end) - int(start) for operation, base, start, end
                  in re.findall(pmm_pattern, before + runtime)}
    assert pool_events
    live = set()
    for operation, base, pages in pool_events:
        assert pages == "128"
        if operation == "map":
            assert base not in live and pmm_events[operation, base] == 128
            live.add(base)
        else:
            assert pmm_events[operation, base] == -128
            live.remove(base)
    assert not re.findall(pool_pattern, runtime)
    free_samples = [tuple(map(int, row)) for row in re.findall(
        r"\[RUNTIME-POOL\] after free used=(\d+) free=(\d+) total=(\d+)", runtime
    )]
    assert free_samples and free_samples[-1][0] == 6
    capacity = len(live) * 128
    assert all(used + free == total == capacity for used, free, total in free_samples)
    admission = re.search(r"\[VFS-SHUTDOWN\] before descriptions=(\d+) refs=(\d+)", serial)
    assert admission
    parents = re.findall(r"\[VFS-SHUTDOWN\] pre-S5 parent=.*", serial)
    parents_settled = len(parents) == 2 and all(
        all(marker in parent for marker in (
            "status=Vacant", "active_lease=false", "pending_blocks=0",
            "transport_pending=false", "mapping_users=Some(0)", "flush_pending=false",
            "unresolved=false",
        ))
        for parent in parents
    )
    shutdown = (admission.groups() == ("0", "0") and parents_settled
                and "[VFS-SHUTDOWN] pre-S5 descriptions=0 refs=0" in serial
                and "[VFS-SHUTDOWN] settlement confirmed before ACPI S5" in serial)
    return {
        "cycles": 100, "samples": samples, "capacity": capacity,
        "occupied": free_samples[-1][0], "free": free_samples[-1][1],
        "provider_maps": sum(operation == "map" for operation, _, _ in pool_events),
        "provider_unmaps": sum(operation == "unmap" for operation, _, _ in pool_events),
        "shutdown_admission_descriptions": int(admission[1]),
        "shutdown_admission_refs": int(admission[2]),
        "shutdown_settled": shutdown,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("serial", type=Path)
    args = parser.parse_args()
    result = verify(args.serial.read_text(errors="replace"))
    print(json.dumps(result, indent=2))
    raise SystemExit(0 if result["shutdown_settled"] else 1)
