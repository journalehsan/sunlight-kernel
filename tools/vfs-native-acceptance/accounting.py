"""Validate and print the resource census for a completed qualification guest."""
import json
from pathlib import Path
import re
import sys

RESOURCE = ("data", "metadata", "chunks", "slots", "regions", "owned_frames")
IPC_ZERO = ("pending_stat", "published_stat", "chdirs", "spawns", "queue", "reply",
            "deferred", "reply_target", "endpoint_messages", "endpoint_waiters")
HEAP = ("heap_live", "heap_backing", "heap_free", "vector_capacity", "handles")
EXTENDED_IPC = ("pid_references", "remote_unsent", "remote_delivered", "remote_pending_callers")

def load(serial):
    rows = {}
    for kind, phase, fields in re.findall(r"\[C2K8C5-(CENSUS|KERNEL|IPC)\] phase=(\S+) ([^\r\n]+)", serial):
        values = {key: int(value) for key, value in re.findall(r"(\w+)=(\d+)", fields)}
        rows.setdefault(phase, {}).setdefault(kind, []).append(values)
    result = {}
    for phase, streams in rows.items():
        assert len(streams["CENSUS"]) == len(streams["KERNEL"]), phase
        combined = [first | second for first, second in zip(streams["CENSUS"], streams["KERNEL"])]
        if "IPC" in streams:
            assert len(combined) == len(streams["IPC"]), phase
            combined = [sample | ipc for sample, ipc in zip(combined, streams["IPC"])]
        result[phase] = combined
    return result

def resources(sample):
    return tuple(sample[k] for k in RESOURCE)

def growth(sample, baseline, data, metadata, chunks):
    assert sample["data"] - baseline["data"] == data, sample
    assert sample["metadata"] - baseline["metadata"] == metadata, sample
    assert sample["slots"] - baseline["slots"] == data + metadata, sample
    assert sample["chunks"] - baseline["chunks"] == chunks, sample
    assert sample["regions"] - baseline["regions"] == chunks, sample
    assert sample["owned_frames"] - baseline["owned_frames"] == chunks * 128, sample

def settled(sample, baseline):
    assert resources(sample) == resources(baseline), (sample, baseline)
    assert sample["descriptions"] == sample["refs"] == 0, sample
    assert all(sample[k] == 0 for k in IPC_ZERO), sample
    assert sample["files"] == 1, sample  # The census OPEN itself is published.
    assert sample["endpoints"] == baseline["endpoints"], sample
    assert sample["handles"] == baseline["handles"], sample

def check(work, case, *, require_extended_ipc=False):
    serial = (work / "serial.log").read_text(errors="replace")
    samples = load(serial)
    if require_extended_ipc:
        assert all(all(field in sample for field in EXTENDED_IPC)
                   for phase in samples.values() for sample in phase)
    if case == "rollback":
        base, = samples["fault-baseline"]
        for fault, pages, metadata, extra_pages, extra_metadata in (
                ("metadata", 255, 1, 1, 1), ("data", 255, 1, 1, 1),
                ("index", 255, 1, 2, 1), ("chunk", 376, 2, 1, 0)):
            before, = samples[f"{fault}-before"]
            failed, = samples[f"{fault}-failed"]
            retry, = samples[f"{fault}-retry"]
            final, = samples[f"{fault}-settled"]
            growth(before, base, pages, metadata, 2)
            assert resources(before) == resources(failed), (before, failed)
            assert all(before[k] == failed[k] for k in HEAP), (before, failed)
            for live in (before, failed, retry):
                assert live["descriptions"] == live["refs"] == live["files"] == 1, live
                assert all(live[k] == 0 for k in IPC_ZERO), live
            growth(retry, before, extra_pages, extra_metadata, int(fault == "chunk"))
            settled(final, base)
            assert all(final[k] == base[k] for k in HEAP), (final, base)
            if require_extended_ipc:
                assert all(final[k] == 0 for k in EXTENDED_IPC), final
        assert serial.count("[C2K8C5-FAULT] frame") == 3
        assert serial.count("[C2K8C5-FAULT] chunk") == 1
    else:
        base, final = samples["matched-settled"]
        peak, = samples["matched-peak"]
        files = 1 if case in "AB" else 2
        growth(peak, base, 4096 * files, 17 * files, 32 * files)
        settled(final, base)
        assert len(samples["concurrent-peak"]) == len(samples["concurrent-settled"]) == 2
        for peak in samples["concurrent-peak"]:
            growth(peak, base, 1024, 6, 8)
        for final in samples["concurrent-settled"]:
            settled(final, base)
        first, second = samples["concurrent-settled"]
        assert all(first[k] == second[k] for k in HEAP), (first, second)
    (work / "census.json").write_text(json.dumps(samples, indent=2) + "\n")

if __name__ == "__main__":
    check(Path(sys.argv[1]), sys.argv[2])
