"""Read-only comparison against the failure states qualified in HW-USB-11B-2A."""
from collections import Counter
import json
from pathlib import Path
import re
import struct
import sys

if not __debug__:
    sys.exit("Run without -O to enable audit assertions")
if len(sys.argv) != 3 or sys.argv[2] not in ("media-error", "indeterminate"):
    sys.exit("usage: audit_usb_fat_failure.py RUN_DIRECTORY media-error|indeterminate")
run = Path(sys.argv[1])
directory, mode = run.parent, run.name
after = (directory / f"{mode}.img").read_bytes()
expected = bytearray((directory / f"{mode}.before.img").read_bytes())
applied = sys.argv[2] == "media-error"

for lba in (1, 7):
    expected[lba * 512 + 488:lba * 512 + 496] = b"\xff" * 8
for lba in (32, 1041):
    assert struct.unpack_from("<I", expected, lba * 512 + 80) == (0,)
    struct.pack_into("<I", expected, lba * 512 + 80, 0x0FFFFFF8)
entry = 2050 * 512 + 96
assert expected[entry:entry + 32] == bytes(32)
expected[entry:entry + 11] = b"HELLO   TXT"
# The application populates volatile DOS modification time and date.
expected[entry + 22:entry + 26] = after[entry + 22:entry + 26]
struct.pack_into("<HI", expected, entry + 26, 20 if applied else 0, 41 if applied else 0)
payload = b"Hello from SunlightOS Ring 3 USB storage!"
expected[2068 * 512:2068 * 512 + len(payload)] = payload
assert after == expected, "closed image differs from the expected failure state"
print("Whole image matches expected failure state, excluding HELLO modification time/date")

serial = (run / "serial.log").read_text()
commands = [line.partition("data=")[2].lower().split()
            for line in (run / "commands.trace").read_text().splitlines() if "data=" in line]
mutations = [(int(command[0], 16), int("".join(command[2:6]), 16))
             for command in commands if command[0] in ("2a", "35")]
assert mutations == [(0x2a, 2050), (0x2a, 1), (0x2a, 7), (0x35, 0), (0x2a, 32),
                     (0x2a, 1041), (0x2a, 2068), (0x2a, 2068), (0x2a, 2050)]
assert commands[-1][0] == "2a"
print("CDB counts", dict(Counter(command[0] for command in commands)), "mutation order", mutations)
after_failure = serial.split("WRITE10 request=114", 1)[1]
for marker in ("[USB-BLK] accepted", "[USB-BLK] WRITE10", "[USB-BLK] SYNC10",
               "authenticated writable receipt", "[USB-ATTACH] clean ", "[USB-ATTACH] clear "):
    assert marker not in after_failure
assert len(re.findall(r"^\[VFS-N1O\] released lease=1$", serial, flags=re.MULTILINE)) == 1
assert "[VFS-SHUTDOWN] before descriptions=0 refs=0" in serial
failure = after_failure.splitlines()[0]
assert "submission=PossiblySubmitted" in failure
assert ("outcome=10 dma_settled=true" if applied else "outcome=17 dma_settled=false") in failure
identity = re.search(r"\[USB-ATTACH\] quarantined lease=(\d+) grant=(\d+) client=(\(\d+, \d+\)) connection=(\d+)", after_failure)
assert identity
lease, grant, client, connection = identity.groups()
receipt = (f"[USB-ATTACH] unclean grant={grant} lease={lease} client={client} "
           f"controller=1 connection={connection} fence=retained dma_retained="
           + ("false" if applied else "true"))
assert after_failure.count(receipt) == 1
assert identity.end() < after_failure.index(receipt) < after_failure.index(f"[VFS-N1O] released lease={lease}")
assert f"released after authenticated unclean withdrawal lease={lease}" in after_failure
assert "[USB-FAT] quarantine contender result=PASS" in after_failure
assert "[USB-FAT] fresh grants denied" in after_failure
status = json.loads((run / "shutdown.json").read_text())["status"]
traced = (run / "trace-events").exists()
if traced:
    for marker in ("[USB-FAT] provider quarantine latched", "[USB-FAT] write /mnt/HELLO.TXT error=Failed",
                   "[USB-FAT] post-fault mkdir denied", "[TTY]  exit: storagectl usb-write-fat -> 1"):
        assert marker in after_failure
if applied:
    if traced:
        retired = after_failure.split(receipt)[1].split("[ACPI] Writing S5 ")[0]
        attempts = re.findall(
            r"retired online client=(\(\d+, \d+\)) op=(\d+) admission=Err\(1\) fence=Err\(1\)",
            retired)
        assert [op for _, op in attempts] == ["20", "9", "10", "14", "15"]
        assert len({peer for peer, _ in attempts}) == 1 and attempts[0][0] != client
        peer = attempts[0][0][:-1] + ","
        assert serial.split("WRITE10 request=114")[0].count(f"recipient=Peer{peer}") >= 2
        print("Online independent client denied lease, WRITE, FLUSH and both fresh grants", attempts[0][0])
    assert status == 0 and "[ACPI] Writing S5 " in after_failure
elif status == 0:
    markers = [
        receipt, "[USB-TERM] verify=false USBCMD=0x0",
        "[USB-TERM] PCI 00:04.0 verify=false",
        "[USB-TERM] verify=true USBCMD=0x0 USBSTS=0x1 IMAN=0x0",
        "[USB-TERM] PCI 00:04.0 verify=true",
        "[USB-TERM] result=Ok(()) outcome=17 dma_settled=true pinned_pages=16 fenced=true",
        "[VFS-N1O] released lease=1", "settlement confirmed before ACPI S5", "[ACPI] Writing S5 ",
    ]
    positions = [after_failure.index(marker) for marker in markers]
    assert positions == sorted(positions)
    assert "S5 blocked" not in after_failure
    # Preserve the firmware's SERR enable bit across both PCI checks.
    command = json.loads((run / "command.json").read_text())
    ovmf = any(arg.startswith("if=pflash,") for arg in command)
    initial, fenced = ("0x0007", "0x403") if ovmf else ("0x0107", "0x503")
    assert re.search(r"\[USB-FW\] PCI 00:04.0 BAR0=0x[0-9a-f]+ command=" + initial + " ", serial)
    assert [line for line in after_failure.splitlines() if line.startswith("[USB-TERM] PCI")] == [
        f"[USB-TERM] PCI 00:04.0 verify={verify} command={fenced} MSI/MSIX=off"
        for verify in ("false", "true")
    ]
    if traced:
        tail = (run / "commands.trace").read_text().rsplit("scsi_disk_new_request", 1)[1]
        assert "[USB-TERM] timeout slot=2 endpoint=3 input=true bytes=13" in serial
        assert "removed generation=2 faulted=true" in after_failure
        assert "usb_xhci_xfer_async" in tail.split("usb_xhci_stop")[0]
        assert tail.count("usb_xhci_stop") == tail.count("usb_xhci_reset") == 1
        stopped = tail.split("usb_xhci_stop")[1]
        assert not any(token in stopped for token in
                       ("usb_xhci_run", "usb_xhci_doorbell_write", "usb_xhci_xfer_"))
        reset = stopped.split("usb_xhci_reset")[1]
        assert reset.count("usb_xhci_slot_disable") == 64
        for endpoint in (1, 3, 4):
            assert f"usb_xhci_ep_disable slotid 2, epid {endpoint}\n" in reset
        print("Observed terminal halt, reset and slot disable with no further submissions")
else:
    assert status is None and "[ACPI] Writing S5 " not in after_failure
    assert after_failure.count("S5 blocked by unsettled controller DMA") == 2
print("One lease release, zero accepted post-failure operations, zero clean receipts")
events = [json.loads(line)["event"] for line in (run / "events.jsonl").read_text().splitlines()]
assert events[8:11] == ["write-hold", "modified-before-eio" if applied else "client-indeterminate",
                        "write-failure-reply"]
if traced:
    for line in (run / "events.jsonl").read_text().splitlines()[11:]:
        record = json.loads(line)
        assert record["event"] == "unexpected-mutation" and record["op"] == 3 and not record["length"]
print("NBD terminal events", events[8:])
