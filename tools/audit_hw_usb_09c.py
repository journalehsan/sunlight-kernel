"""Join active-case journals to native caller, TD and issuer evidence."""

import argparse
import collections
import hashlib
import json
from pathlib import Path
import re


def ledger(root):
    counts = collections.Counter()
    rows = []
    expected = "feb47c8a8a2c0fb94812b82a1993ed70767c03a51342cb7e077db407820ecffa"
    fixtures = 0
    for record in sorted(root.rglob("media-hashes.json")):
        hashes = json.loads(record.read_text())
        with record.with_name("fixture.img").open("rb") as closed:
            if {hashes["before"], hashes["after"], hashlib.file_digest(closed, "sha256").hexdigest()} != {expected}:
                raise ValueError(f"fixture changed: {record}")
        fixtures += 1
    for path in sorted(root.rglob("events.jsonl")):
        events = [json.loads(line) for line in path.read_text().splitlines()]
        serial = path.with_name("serial.log").read_text(errors="replace")
        folder = str(path.parent.relative_to(root))
        window = []
        for event in events:
            if event["event"] == "begin":
                window = []
            window.append(event)
            if event["event"] != "pass":
                continue
            action = event["action"]
            counts[folder, action] += 1
            if action == "queued":
                continue
            by_kind = {item["event"]: item for item in window}
            result = by_kind["result"]
            outstanding = by_kind["outstanding"]
            rid = result["request"]
            start = serial.index(f"[USB-BLK] accepted request={rid} ")
            issue = list(re.finditer(
                r"\[BLOCK-AUTH\] issue role=1 recipient=Peer\((\d+), (\d+), (\d+)\) provider=Peer(\([^)]+\)) generation=(\d+) device=Device \{ key: 3, connection: (\d+), controller: (\d+)",
                serial[:start]))[-1]
            if (result["client"] != f"({issue[1]}, {issue[2]})" or
                    (result["connection"], result["controller"]) != (issue[6], issue[7])):
                raise ValueError(f"issuer binding mismatch: {folder} request {rid}")
            boundary = serial.find("[USB-BLK] accepted request=", start+1)
            local = serial[start:boundary if boundary >= 0 else None]
            td = outstanding["td"]
            submit = local.index(f"bulk-submit endpoint={outstanding['endpoint']} trb={td} bytes=1024")
            terminal = re.search(r"bulk-complete endpoint=|\[USB-MSC-R3\] cancelled generation=|faulted=true", local[submit:])
            if not terminal:
                raise ValueError(f"no transport boundary: {folder} request {rid}")
            during = local[submit:submit+terminal.start()]
            if ("buttons=1 dx=0 dy=0 ack=true" not in during or
                    "buttons=0 dx=0 dy=0 ack=true" not in during or " keyboard=" not in during):
                raise ValueError(f"HID publication missing: {folder} request {rid}")
            if "[USB-TEST] shift-ack=" in during and not re.search(
                    r"shift-ack=true.*shift-ack=false", during, re.S):
                raise ValueError(f"modifier order: {folder} request {rid}")
            trigger = {"cancel":"guest-cancel", "remove":"emulator-detach-or-cancel",
                       "issuer":"guest-issuer", "exit":"guest-exit", "revoke":"guest-revoke",
                       "fence":"guest-timeout-before-release"}[action]
            seq = [by_kind[name]["seq"] for name in ("hold", "outstanding", trigger, "release")]
            if seq != sorted(set(seq)):
                raise ValueError(f"event order: {folder} request {rid}")
            rows.append(dict(run=folder, action=action, request=rid, client=issue.groups()[:3],
                             provider=issue[4], sm_grant=issue[5], handle=result["grant"],
                             connection=issue[6], controller=issue[7], slot=outstanding["slot"],
                             ep=outstanding["endpoint"], td=td, dma=outstanding["dma"],
                             packet=outstanding["packet"], sequence=seq, hid=result["hid"]))
    return dict(fixtures=fixtures, passed={f"{folder}/{action}": count
                                          for (folder, action), count in counts.items()}, rows=rows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    print(json.dumps(ledger(parser.parse_args().root), indent=2))
