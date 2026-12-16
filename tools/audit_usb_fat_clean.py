"""Read-only post-S5 audit of a native HW-USB-11B clean fixture."""
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys


if not __debug__:
    sys.exit("Run without -O to enable audit assertions")


def audit(run, rounds):
    disk = run.parent / (run.name + ".img")
    hashes = json.loads((run / "hashes.json").read_text())
    assert json.loads((run / "shutdown.json").read_text()) == {"status": 0}
    image = disk.read_bytes()
    assert hashlib.sha256(image).hexdigest() == hashes["after"] != hashes["before"]
    assert hashlib.sha256((run.parent / (run.name + ".before.img")).read_bytes()).hexdigest() == hashes["before"]
    assert image[32*512:1041*512] == image[1041*512:2050*512]
    subprocess.run(["fsck.fat", "-vn", disk], check=True)
    expected = {
        "README.TXT": b"SunlightOS HW-USB-11A-1\n",
        "DATA.BIN": bytes((i*29 + i//512*17) % 256 for i in range(8192)),
        "HELLO.TXT": b"Hello from SunlightOS Ring 3 USB storage!",
        "STRIDE.BIN": bytes((i*37 + i//512*19) % 256 for i in range(3073)),
    }
    names = subprocess.check_output(["mdir", "-b", "-i", disk, "::/"], text=True).splitlines()
    log = (run / "serial.log").read_text(errors="replace")
    extra = []
    if rounds:
        assert re.findall(r"^\[USB-FAT\] round=(\d+) verified and deleted$", log, re.M) == list(map(str, range(1, rounds+1)))
        if "[USB-FAT] rmdir=Err" in log:
            extra = ["::/EMPTY/"]
            assert not subprocess.check_output(["mdir", "-b", "-i", disk, "::/EMPTY/"])
    assert sorted(names) == sorted(["::/" + name for name in expected] + extra), names
    for name, payload in expected.items():
        assert subprocess.check_output(["mtype", "-i", disk, "::/" + name]) == payload
    assert "[USB-MSC] probing PCI" not in log and log.count("[USB-DIRECT] claim PCI") == 1
    assert "pages=16 retained" in log and "retirement ring budget exhausted" not in log
    assert "flush_pending=false retained_data=0 unresolved=false" in log
    peer = re.search(r"authenticated Registration .*pid: (\d+), incarnation: (\d+), address_space_generation: (\d+)", log)
    assert "recipient=Peer(" + ", ".join(peer.groups()) + ")" in log
    scsi = []
    commands = []
    for line in (run / "commands.trace").read_text().splitlines():
        if "scsi_disk_new_request" in line:
            cdb = bytes.fromhex(line.split("data=")[1])
            assert cdb[0] in (0x00, 0x12, 0x1a, 0x25, 0x28, 0x2a, 0x35)
            if cdb[0] in (0x28, 0x2a, 0x35):
                commands.append((cdb[0], int.from_bytes(cdb[2:6], "big")))
            if cdb[0] == 42:
                assert cdb[7:9] == b"\0\1"
                scsi.append("W" + str(int.from_bytes(cdb[2:6], "big")))
            elif cdb[0] == 53:
                scsi.append("F")
    print(hashes, names, scsi)
    lease, grant, client = re.search(r"USB-ATTACH\] reserved lease=(\d+) grant=(\d+) client=(\(\d+, \d+\)) connection=3", log).groups()
    write = re.search(rf"committed preflight lease={lease} generation=(\d+) right=4", log)[1]
    assert client == f"({peer[1]}, {peer[2]})"
    requests = re.findall(r"^\[USB-BLK\] accepted request=(\d+) .* lba=(\d+) bytes=(\d+)$", log, re.M)
    completed = re.findall(r"^\[USB-BLK\] (terminal|WRITE10|SYNC10) request=(\d+) .*?outcome=(\d+)", log, re.M)
    assert len(requests) == len(completed) == len(commands)
    for (number, sector, size), (op, req, outcome), (code, lba) in zip(requests, completed, commands):
        assert number == req and outcome == "0" and int(sector) == lba
        assert code == {"terminal": 40, "WRITE10": 42, "SYNC10": 53}[op]
        assert int(size) == (0 if code == 53 else 512)
    print("requests", len(commands), "mutations and flushes", len(scsi))
    ops = []
    for op, req, lba, size in re.findall(
            rf"USB-BLK\] (WRITE10|SYNC10) request=(\d+) grant={grant} connection=3 controller=1 lba=(\d+) bytes=(\d+) submission=PossiblySubmitted result=Ok\(\(\)\) outcome=0 dma_settled=true", log):
        assert f"accepted request={req} client={client} controller=1 connection=3 grant={write if op == 'WRITE10' else grant} lba={lba} bytes={size}" in log
        ops.append("F" if op == "SYNC10" else "W" + lba)
    assert ops == scsi and ops[-1] == "F" and "W2050" in ops
    pos = 0
    for marker in ["before legacy probe", "claim PCI 00:04.0", f"SYNC10 request={req} ",
                   f"synchronized writable USB FAT lease={lease}", f"sealed grant={grant} lease={lease}",
                   f"revoked USB grant lease={lease}", f"released lease={lease}",
                   f"clean grant={grant} lease={lease} committed=true",
                   "authenticated writable receipt confirmed",
                   f"clear grant={grant} lease={lease} committed=true", "pre-S5 descriptions=0 refs=0",
                   "active_lease=false pending_blocks=0 transport_pending=false", "[ACPI] Writing S5"]:
        pos = log.index(marker, pos) + len(marker)
    for marker in ("[VFS-N1O] released lease=", "[USB-ATTACH] reserved ",
                   "[USB-ATTACH] sealed ", "[USB-ATTACH] clean ", "[USB-ATTACH] clear ",
                   "[VFS-SHUTDOWN] revoked USB grant lease=", "[USB-DIRECT] DMA generation="):
        assert log.count(marker) == 1, marker
    if (run / "events.jsonl").exists():
        events = [json.loads(row) for row in (run / "events.jsonl").read_text().splitlines()]
        holds = [i for i, row in enumerate(events) if row["event"] == "hid-hold"]
        assert [events[i]["op"] for i in holds] == [1, 3]
        for i, op in zip(holds, ("WRITE10", "SYNC10")):
            done = events[i+6]
            assert done["event"] == "hid-complete-before-reply"
            assert events[i+7]["event"] == ("write-success-reply" if op == "WRITE10" else "flush-success-reply")
            req = done["request"]
            window = log.split(f"accepted request={req} ", 1)[1].split(f"{op} request={req} ", 1)[0]
            assert re.findall(r"hid-completion-during-bulk hid_slot=(\d+)", window) == list("11212")
            for edge in events[i+1:i+6]:
                assert edge["event"] == "hid-edge" and edge["rx"] in window and edge["ack"] in window
            assert [events[i+j]["input"] for j in (3, 5)] == [True, False]
            assert all(f"buttons={state} " in events[i+j]["ack"] for j, state in ((1, 0), (2, 1), (4, 0)))
    assert disk.read_bytes() == image
    print("PASS", run)


if __name__ == "__main__":
    audit(Path(sys.argv[1]), int(sys.argv[2]))
