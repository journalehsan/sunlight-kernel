"""Reconcile compositor receipts after window teardown and guest quiescence."""
import argparse
from collections import Counter
import json
from pathlib import Path
import re


def reconcile(serial, gpu_trace=None):
    live = {kind: {} for kind in ("dma", "grants", "endpoints", "reply", "shm", "views")}
    created, destroyed, peaks = Counter(), Counter(), Counter()
    errors, recovered, quarantined = [], [], []
    retired_dma = []

    def create(kind, key, value):
        if key in live[kind]:
            errors.append(f"duplicate {kind} creation {key}")
        live[kind][key] = value
        created[kind] += 1
        peaks[kind] = max(peaks[kind], len(live[kind]))

    def retire(kind, key, value):
        if live[kind].pop(key, None) != value:
            errors.append(f"mismatched {kind} retirement {key}")
        destroyed[kind] += 1

    for kind, action, data in re.findall(r"^\[05I-(DMA|SHM|CAP|ENDPOINT|REPLY)\] (\w+) (.+)$", serial, re.M):
        row = dict(pair.split("=", 1) for pair in data.split())
        if kind == "DMA":
            key, value = (row["vm"], row["id"]), (row["base"], row["pages"])
            if action == "allocate":
                for old_base, old_pages in live["dma"].values():
                    if (int(old_base) < int(value[0]) + int(value[1]) * 4096
                            and int(value[0]) < int(old_base) + int(old_pages) * 4096):
                        errors.append(f"DMA overlaps an outstanding allocation {key}")
                create("dma", key, value)
            elif action == "reclaim":
                retire("dma", key, value)
                retired_dma.append((key, row["result"], int(row["issued"])))
                if row["issued"] != row["completed"] or int(row["issued"]) not in range(1, 23):
                    errors.append(f"unbalanced commands for {key}")
                if row["result"] == "Ok(())" and int(row["issued"]) != 22:
                    errors.append(f"incomplete successful command chain for {key}")
                if row["recovery"] == "true":
                    recovered.append(key)
            elif action == "quarantine":
                quarantined.append(key)
        elif kind == "SHM":
            token, pages = row["token"], row["pages"]
            if action == "create":
                create("shm", token, pages)
            if action == "reclaimed":
                retire("shm", token, pages)
            else:
                if live["shm"].get(token) != pages:
                    errors.append(f"view without live backing {token}")
                key = (token, row["pid"], row["vm"], row["va"])
                if action in ("create", "map"):
                    create("views", key, pages)
                elif action == "unmap":
                    retire("views", key, pages)
            if int(row["views"]) != sum(key[0] == token for key in live["views"]):
                errors.append(f"view count mismatch {token}")
        elif kind == "CAP":
            ep, token = (row["vm"], row["endpoint"]), row["token"]
            if action == "publish":
                if ep not in live["endpoints"]:
                    errors.append(f"capability without live endpoint {ep}")
                create("grants", token, ep)
            elif action == "revoke":
                retire("grants", token, ep)
        elif kind == "ENDPOINT":
            ep = (row["vm"], row["endpoint"])
            if action == "open":
                create("endpoints", ep, ep)
            elif action == "revoke":
                retire("endpoints", ep, ep)
                if ep in live["grants"].values():
                    errors.append(f"grants survived endpoint revocation {ep}")
        elif kind == "REPLY":
            key = (row["vm"], row["token"])
            value = (row["endpoint"], row["caller"], row["incarnation"], row["call"])
            if action == "defer":
                create("reply", key, value)
                if int(row["detail"]) == 0:
                    errors.append(f"missing original deadline for {key}")
            elif action in ("complete", "discard", "withdraw", "reap"):
                retire("reply", key, value)

    if not created["dma"] or not created["shm"]:
        errors.append("no complete rendering population")
    if "[ACPI] Writing S5" not in serial:
        errors.append("no orderly shutdown marker")
    for kind in ("dma", "reply", "shm", "views"):
        if live[kind]:
            errors.append(f"unsettled {kind}: {len(live[kind])}")
    if len(live["endpoints"]) > 1 or any(ep not in live["endpoints"] for ep in live["grants"].values()):
        errors.append("unexpected surviving compositor authority")
    if quarantined:
        errors.append("quarantined DMA is not reclaimed")
    resources = None
    if gpu_trace is not None:
        resources = reconcile_gpu(gpu_trace, retired_dma, errors)
    return dict(status="PASS" if not errors else "FAIL", errors=errors, recovered=recovered,
                quarantined=quarantined, gpu=resources, classes={
                    kind: dict(initial=0, created=created[kind], destroyed=destroyed[kind],
                               final=len(entries), peak=peaks[kind],
                               final_identities=[(key, value) for key, value in entries.items()])
                    for kind, entries in live.items()
                })


def reconcile_gpu(trace, retired_dma, errors):
    blocks = trace.split("virtio_gpu_cmd_ctx_create ctx 0x1, name cube")[1:]
    if len(blocks) != len(retired_dma):
        errors.append("QEMU cube context count differs from retired DMA tickets")
    creates = destroys = 0
    for block, (key, status, commands) in zip(blocks, retired_dma):
        if status != "Ok(())" or commands != 22:
            errors.append(f"unqualified device error for {key}")
            continue
        teardown = block.split("virtio_gpu_cmd_ctx_destroy ctx 0x1", maxsplit=1)
        if len(teardown) != 2:
            errors.append(f"context not destroyed for {key}")
            continue
        active = teardown[0]
        order = (
            r"res_create_3d res (0x[4-7]),|ctx_res_attach ctx 0x1, res (0x[4-7])|"
            r"ctx_res_detach ctx 0x1, res (0x[4-7])|res_unref res (0x[4-7])|"
            r"res_back_attach res (0x4)\b|res_back_detach res (0x4)\b|"
            r"(cmd_ctx_submit ctx 0x1)|(cmd_res_xfer_fromh_3d res 0x4)|(fence_resp)"
        )
        events = [(next(index for index, value in enumerate(match) if value),
                   next(value for value in match if value)) for match in re.findall(order, active)]
        expected = [(0, "0x4"), (4, "0x4"), (1, "0x4")]
        for resource in ("0x5", "0x6", "0x7"):
            expected.extend(((0, resource), (1, resource)))
        expected.extend(((6, "cmd_ctx_submit ctx 0x1"), (7, "cmd_res_xfer_fromh_3d res 0x4"),
                         (8, "fence_resp")))
        for resource in ("0x7", "0x6", "0x5", "0x4"):
            expected.append((2, resource))
            if resource == "0x4":
                expected.append((5, resource))
            expected.append((3, resource))
        if events != expected:
            errors.append(f"unexpected resource identity/order for {key}")
        creates += sum(index == 0 for index, _ in events)
        destroys += sum(index == 3 for index, _ in events)
    return dict(contexts_created=len(blocks),
                contexts_destroyed=sum("virtio_gpu_cmd_ctx_destroy ctx 0x1" in block for block in blocks),
                resources_created=creates, resources_destroyed=destroys)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("serial", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--gpu-trace", type=Path)
    args = parser.parse_args()
    result = reconcile(args.serial.read_text(errors="replace"),
                       args.gpu_trace.read_text() if args.gpu_trace else None)
    args.output.write_text(json.dumps(result, indent=2))
    raise SystemExit(result["status"] != "PASS")
