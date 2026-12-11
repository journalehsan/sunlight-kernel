#!/usr/bin/env python3
"""Check the HW-USB-11A native run artifacts, including retained failed attempts."""
import argparse
from collections import Counter
import json
from pathlib import Path
import re


def audit(path, case, cycles):
    serial = (path / "serial.log").read_text(errors="replace")
    trace = (path / "commands.trace").read_text()
    hashes = json.loads((path / "hashes.json").read_text())
    assert hashes["before"] == hashes["after"], "primary fixture changed"
    assert hashes["replacement_before"] == hashes["replacement_after"], "replacement fixture changed"
    assert json.loads((path / "shutdown.json").read_text()) == {"status": 0}, "QEMU exit"
    command = json.loads((path / "command.json").read_text())
    cpus = int(command[command.index("-smp") + 1])
    assert f"{cpus - 1} AP(s) online ({cpus} total logical CPUs)" in serial, "SMP bring-up"
    ordered = ("[USB-FW] preparation settled", "[USB-DIRECT] reserved PCI 00:04.0",
               "[USB-DIRECT] claim PCI 00:04.0", "[VFS]  Registered as 'vfs'",
               "[BLOCK-AUTH] issue role=3", "sector0=Ok(())", "[SESSION] switched to F2 GraphicalDesktop")
    for marker in ordered:
        assert marker in serial, marker
    assert serial.index(ordered[0]) < serial.index(ordered[1]) < serial.index(ordered[2])
    assert max(serial.index(ordered[i]) for i in (2, 3)) < serial.index(ordered[4])
    assert serial.index(ordered[4]) < serial.index(ordered[5]) < serial.index(ordered[6])
    registered = re.search(r"\[VFS-N1J\] authenticated Registration .*pid: (\d+), incarnation: (\d+), address_space_generation: (\d+)", serial)
    assert registered and "recipient=Peer(" + ", ".join(registered.groups()) + ")" in serial.split(ordered[6])[0]
    assert "[USB-MSC] probing PCI" not in serial and serial.count("[USB-DIRECT] claim PCI") == 1
    for marker in ("[USB-MOUSE] boot mouse ready", "[USB-HID] boot keyboard ready",
                   "[USB-INVENTORY] source=1", "[USB-FAT] entry=README.TXT", "[USB-FAT] entry=DATA.BIN",
                   "[VFS-SHUTDOWN] pre-S5 descriptions=0 refs=0",
                   "[VFS-SHUTDOWN] settlement confirmed before ACPI S5", "[ACPI] Writing S5 "):
        assert marker in serial, marker
    parents = re.findall(r"^\[VFS-SHUTDOWN\] pre-S5 parent=\d+ (.*)$", serial, re.M)
    expected = cycles + (case == "replace")
    assert len(parents) == (2 if case == "replace" else 1)
    assert all(parent.startswith("status=Vacant committed=None active_lease=false pending_blocks=0 transport_pending=false")
               and "flush_pending=false retained_data=0 unresolved=false" in parent for parent in parents)
    commits = re.findall(r"^\[VFS-C2J1A-NATIVE\] committed parent=\d+ lease=(\d+)$", serial, re.M)
    releases = re.findall(r"^\[VFS-N1O\] released lease=(\d+)$", serial, re.M)
    revokes = re.findall(r"^\[VFS-SHUTDOWN\] revoked USB grant lease=(\d+)$", serial, re.M)
    assert len(set(commits)) == expected and commits == releases == revokes, "lease settlement"

    cdbs = [bytes.fromhex(row) for row in re.findall(r"scsi_disk_new_request .*?data=([0-9a-fA-F ]+)", trace)]
    assert {cdb[0] for cdb in cdbs} <= {0x00, 0x12, 0x1a, 0x25, 0x28}, "unexpected CDB"
    sectors = [int.from_bytes(cdb[2:6], "big") for cdb in cdbs if cdb[0] == 0x28]
    accepted = re.findall(r"^\[USB-BLK\] accepted request=(\d+) .*lba=(\d+) bytes=512$", serial, re.M)
    terminal = re.findall(r"^\[USB-BLK\] terminal request=(\d+) outcome=(\d+)$", serial, re.M)
    assert sectors and sectors == [int(lba) for _, lba in accepted], "CDB/provider LBA mismatch"
    assert Counter(request for request, _ in accepted) == Counter(request for request, _ in terminal)
    if case != "flight":
        for marker in ("read=/mnt/README.TXT bytes=24 fnv=f230b3d8dbfc106b",
                       "read=/mnt/DATA.BIN bytes=8192 fnv=4a275d4d2552d325"):
            assert serial.count("[USB-FAT] " + marker + "\n") == cycles, marker
    if case == "mount":
        assert serial.count("[USB-FAT] VFS rejected filesystem mutation errno=30\n") == cycles
        assert serial.count("[USB-FAT] unmounted mount=") == cycles
    if case in ("closed", "held", "replace"):
        assert re.search(rf"^\[USB-VFS\] disconnect .*handles={int(case != 'closed')}$", serial, re.M)
    if case in ("held", "replace"):
        assert "[USB-FAT] invalidated attachment rejected" in serial
    if case == "replace":
        assert "[USB-FAT] old descriptor rejected replacement=2" in serial
        assert "[USB-FAT] verified replacement mount=" in serial
        assert re.search(r"^\[BLOCK-AUTH\] issue role=3 .*connection: 4,", serial, re.M)
    failures = [(request, outcome) for request, outcome in terminal if outcome != "0"]
    if case == "flight":
        events = [json.loads(row) for row in (path / "events.jsonl").read_text().splitlines()]
        assert [row["event"] for row in events] == ["hold", "outstanding", "emulator-detach-or-cancel", "release"]
        assert (events[0]["offset"], events[0]["length"]) == (2051 * 512, 512)
        assert any("scsi_req_cancel" in row for row in events[2]["trace"]), "missing QEMU cancellation"
        assert failures == [(events[1]["request"], "3")], failures
        assert f"cancelled generation=3 endpoint=3 trb=0x{events[1]['trb']}" in serial
    else:
        assert not failures, failures
    if cycles > 1:
        ledger = [json.loads(row) for row in (path / "cycles.jsonl").read_text().splitlines()]
        assert [row["cycle"] for row in ledger] == list(range(1, cycles + 1))
        assert [row["lease"] for row in ledger] == releases
        assert all(len({row[key] for row in ledger}) == cycles for key in ("mount", "grant"))
        assert len({row["source"] for row in ledger}) == 1 and "[USB-INVENTORY] removed" not in serial
        counts = re.findall(r"^\[VFS-C1E2\] retained reservations=(\d+) backends=(\d+) lease=active descriptors=(\d+)$", serial, re.M)
        assert counts == [("1", "1", "0")] * cycles, counts
    return dict(sectors=len(sectors), released=releases, opcodes=sorted({f"{cdb[0]:02x}" for cdb in cdbs}),
                cycles=cycles, parents=parents)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run", type=Path)
    parser.add_argument("case", choices=("mount", "closed", "held", "replace", "flight"))
    parser.add_argument("--cycles", type=int, default=1)
    args = parser.parse_args()
    try:
        evidence = audit(args.run, args.case, args.cycles)
    except (AssertionError, OSError, ValueError) as error:
        parser.exit(1, f"FAIL {args.run}: {str(error) or 'trace assertion'}\n")
    print(json.dumps(dict(run=str(args.run), status="PASS", **evidence)))


if __name__ == "__main__":
    main()
