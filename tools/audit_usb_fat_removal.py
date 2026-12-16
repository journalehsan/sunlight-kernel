"""Audit closed writable removal fixtures without mounting or modifying them."""
from collections import Counter
import hashlib
import json
from pathlib import Path
import re
import struct
import subprocess
import sys


def audit(run):
    if not __debug__:
        sys.exit("assertions required")
    disk = run.with_suffix(".img")
    before = run.with_suffix(".before.img").read_bytes()
    after = disk.read_bytes()
    hashes = json.loads((run / "hashes.json").read_text())
    assert hashlib.sha256(before).hexdigest() == hashes["before"] != hashes["after"]
    assert hashlib.sha256(after).hexdigest() == hashes["after"]
    replacement = hashes["replacement_before"]
    assert replacement == hashes["replacement_after"]
    if replacement:
        assert replacement == "2514f1f01736c491798499b44cbda7469efc09d2f7de5ce667c151efe0225766"
        assert hashlib.sha256(run.with_name(run.name + "-B.img").read_bytes()).hexdigest() == replacement
    assert json.loads((run / "shutdown.json").read_text()) == {"status": 0}
    log = (run / "serial.log").read_text()
    trace = (run / "commands.trace").read_text()
    commands = [bytes.fromhex(line.split("data=")[1]) for line in trace.splitlines()
                if "scsi_disk_new_request" in line]
    assert all(c[0] in (0, 0x12, 0x1a, 0x25, 0x28, 0x2a, 0x35) for c in commands)
    io = [(c[0], int.from_bytes(c[2:6], "big")) for c in commands if c[0] in (40, 42, 53)]
    print(hashes, Counter(op for op, _ in io), [(op, lba) for op, lba in io if op != 40])
    accepted = re.findall(r"^\[USB-BLK\] accepted request=(\d+) .* lba=(\d+) bytes=(\d+)", log, re.M)
    done = re.findall(r"^\[USB-BLK\] (terminal|WRITE10|SYNC10) request=(\d+) .*?outcome=(\d+)", log, re.M)
    assert len(accepted) == len(done) == len(io)
    assert len(set(req for req, _, _ in accepted)) == len(accepted)
    flight = (run / "events.jsonl").exists()
    for (req, sector, size), (name, number, outcome), (op, lba) in zip(accepted, done, io):
        assert req == number and int(sector) == lba
        assert int(size) == (0 if op == 53 else 512)
        assert op == {"terminal": 40, "WRITE10": 42, "SYNC10": 53}[name]
        assert outcome == ("17" if flight and number == "114" else "0")
    for marker in ("[USB-ATTACH] unclean grant=7 lease=1", "[VFS-N1O] released lease=1",
                   "released after authenticated unclean withdrawal lease=1", "[ACPI] Writing S5"):
        assert log.count(marker) == 1, marker
    assert log.index("[USB-ATTACH] unclean") < log.index("[VFS-N1O] released") < log.index("[ACPI] Writing S5")
    assert "fence=retained" in log and "pre-S5 descriptions=0 refs=0" in log
    assert "unresolved=false retained_dma=0 reclaimed_dma=0" in log
    assert not any(m in log for m in ("[USB-ATTACH] clean ", "[USB-ATTACH] clear ",
                                      "authenticated writable receipt confirmed", "S5 blocked"))
    assert "[USB-BLK] accepted" not in log.split("[USB-INVENTORY] removed source=1")[1]
    check = subprocess.run(["fsck.fat", "-vn", disk], capture_output=True, text=True)
    print(check.stdout)
    payload = b"Hello from SunlightOS Ring 3 USB storage!"
    if flight:
        assert check.returncode == 1 and io[-1] == (42, 2050)
        assert Counter(op for op, _ in io) == {40: 100, 42: 8, 53: 1}
        assert "PORTSC=0x202a0 USBCMD=0x1 USBSTS=0x8 submissions=fenced" in log
        assert "fence=retained dma_retained=true" in log
        assert "verify=false USBCMD=0x0 USBSTS=0x9 IMAN=0x1" in log
        assert "verify=true USBCMD=0x0 USBSTS=0x1 IMAN=0x0" in log
        assert log.count("MSI/MSIX=off") >= 2
        assert done[-1] == ("WRITE10", "114", "17")
        assert "result=Err(Offline) outcome=17 dma_settled=false" in log
        assert "result=Ok(()) outcome=17 dma_settled=true pinned_pages=16 fenced=true" in log
        journal = [json.loads(line) for line in (run / "events.jsonl").read_text().splitlines()]
        events = [record["event"] for record in journal]
        assert journal[9]["request"] == "114"
        for record in journal[12:]:
            assert record["event"] == "unexpected-mutation" and record["op"] == 3 and not record["length"]
        assert events[8:12] == ["write-hold", "submitted-before-detach",
                                "emulator-detach-or-cancel", "write-failure-reply"]
        tail = trace.rsplit("scsi_disk_new_request", 1)[1]
        assert tail.count("usb_xhci_stop") == tail.count("usb_xhci_reset") == 1
        stopped = tail.split("usb_xhci_stop")[1]
        assert stopped.split("usb_xhci_reset")[1].count("usb_xhci_slot_disable") == 64
        assert not any(s in stopped for s in ("usb_xhci_run", "usb_xhci_doorbell_write", "usb_xhci_xfer_"))
        expected = bytearray(before)
        for lba in (1, 7):
            expected[lba*512+488:lba*512+496] = b"\xff" * 8
        for lba in (32, 1041):
            struct.pack_into("<I", expected, lba*512+80, 0x0FFFFFF8)
        entry = 2050*512+96
        expected[entry:entry+11] = b"HELLO   TXT"
        expected[entry+22:entry+26] = after[entry+22:entry+26]
        expected[2068*512:2068*512+len(payload)] = payload
        assert expected == after
    else:
        assert check.returncode == 0 and after[32*512:1041*512] == after[1041*512:2050*512]
        held = "held=Some(" in log
        assert "fence=retained dma_retained=false" in log
        assert Counter(op for op, _ in io) == {40: 415 if held else 405, 42: 56, 53: 1}
        assert re.search(r"USB-VFS\] disconnect mount=\d+ local=3 handles=" + ("2" if held else "0"), log)
        assert "[USB-VFS] withdrawn mount=" in log
        if held:
            assert log.count("[USB-FAT] stale read=Err(BadFd) write=Err(BadFd)") == 1 + bool(replacement)
            assert log.index("stale read=Err") < log.index("[USB-ATTACH] unclean")
            assert log.index("[USB-FAT] descriptions closed") < log.index("[USB-ATTACH] unclean")
        if replacement:
            assert "[USB-INVENTORY] source=2 connection=4" in log
            assert "[USB-FAT] replacement isolated source=2" in log
            assert "quarantine fresh grants write=1 flush=1" in log
        armed = log.index("[USB-FAT] remove armed")
        assert log.index("[USB-INVENTORY] removed source=1") > armed
        assert "[USB-BLK] accepted" not in log[armed:]
        assert not re.search(r"^\[USB-BLK\] (terminal|WRITE10|SYNC10) request=", log[armed:], re.M)
        assert "[USB-FAT] quarantine contender result=PASS" in log
        assert "[USB-FAT] stale mount rejected" in log
        assert "quarantine contender lease=1 write=1 flush=1 result=PASS" in log
        for name, data in {
            "HELLO.TXT": payload,
            "STRIDE.BIN": bytes((i*37+i//512*19) % 256 for i in range(3073)),
            "DATA.BIN": bytes((i*29+i//512*17) % 256 for i in range(8192)),
            "README.TXT": b"SunlightOS HW-USB-11A-1\n",
        }.items():
            assert subprocess.check_output(["mtype", "-i", disk, "::/" + name]) == data
    assert disk.read_bytes() == after


if __name__ == "__main__":
    audit(Path(sys.argv[1]))
