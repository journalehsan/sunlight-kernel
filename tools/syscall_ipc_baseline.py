#!/usr/bin/env python3
"""Collect release syscall and ordinary IPC batch measurements in QEMU."""

import argparse
import hashlib
import json
import math
from pathlib import Path
import re
import statistics
import subprocess

from test_vfs_integrated_guest import run


SAMPLES = 9
WORKLOADS = {
    0: "native-raw-getpid",
    1: "native-c-getpid-syscall",
    2: "helios-getpid",
    3: "helios-gettid",
    4: "getuid",
    5: "getgid",
    8: "ipc-round-trip",
    9: "ipc-round-trip-with-deadline",
}
PROBES = {
    "pid-native": "NATIVE_PID",
    "pid-helios": "HELIOS",
    "ipc-echo": "IPC_SERVER",
    "ipc-send": "IPC_CLIENT",
}
PIPELINES = {
    "ipc": "/mnt/ipc-echo | /mnt/ipc-send",
    "native-loaded": "/mnt/ipc-echo | /mnt/ipc-send load | /mnt/pid-native load",
    "helios-loaded": "/mnt/ipc-echo | /mnt/ipc-send load | /mnt/pid-helios load",
}
ROW = re.compile(r"\[SYSCALL-IPC-BENCH\] ((?:\d+ ){5}\d+)")
REPLAY_PIPELINES = {
    "ordinary": PIPELINES["ipc"],
    "wide": "/mnt/ipc-echo wide | /mnt/ipc-send",
    "repeat": PIPELINES["ipc"],
}


def file_hash(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def collect(serial):
    fields = ("workload", "worker", "sample", "count", "start_ns", "end_ns")
    return [dict(zip(fields, map(int, match.split()))) for match in ROW.findall(serial)]


def summarize(rows, workloads, workers, load=False):
    load_rows = [row for row in rows if row["workload"] == 10]
    if len(load_rows) != int(load):
        raise RuntimeError(f"Expected {int(load)} IPC load intervals, got {len(load_rows)}")
    summary = []
    for workload in workloads:
        for worker in workers:
            selected = [row for row in rows
                        if row["workload"] == workload and row["worker"] == worker]
            if sorted(row["sample"] for row in selected) != list(range(SAMPLES)):
                raise RuntimeError(f"Incomplete samples for {workload=}, {worker=}: {selected}")
            values = []
            for row in selected:
                elapsed = row["end_ns"] - row["start_ns"]
                if row["count"] <= 0 or elapsed <= 0:
                    raise RuntimeError(f"Batch too short for the guest clock or invalid: {row}")
                if load and not (load_rows[0]["start_ns"] <= row["start_ns"]
                                 <= row["end_ns"] <= load_rows[0]["end_ns"]):
                    raise RuntimeError(f"Batch outside IPC load interval: {row}")
                values.append(elapsed / row["count"])
            values.sort()
            summary.append({
                "workload": WORKLOADS[workload],
                "worker": bool(worker),
                "median_ns_per_operation": statistics.median(values),
                "p95_batch_ns_per_operation": values[math.ceil(0.95 * len(values)) - 1],
                "p99_batch_ns_per_operation": values[math.ceil(0.99 * len(values)) - 1],
                "operations_per_second": 1e9 * sum(row["count"] for row in selected)
                / sum(row["end_ns"] - row["start_ns"] for row in selected),
            })
    if len(rows) != len(summary) * SAMPLES + len(load_rows):
        raise RuntimeError(f"Unexpected benchmark rows: {rows}")
    return summary


class Measurements:
    def __init__(self, metadata):
        self.qemu_options = ["-accel", metadata["accelerator"]]
        self.metadata = metadata
        self.replay = metadata.get("replay", False)
        self.tails = metadata.get("tails", False)
        self.pipelines = ({"ordinary": PIPELINES["ipc"]} if self.tails else
                          REPLAY_PIPELINES if self.replay else PIPELINES)
        if metadata.get("park"):
            self.pipelines = {"ordinary": PIPELINES["ipc"],
                              "park": "/mnt/ipc-echo park | /mnt/ipc-send park",
                              "repeat": PIPELINES["ipc"]}
        if metadata.get("terminals"):
            self.pipelines = {name: f"/mnt/ipc-echo {mode} | /mnt/ipc-send {mode}"
                              for name, mode in (("close", "x"), ("timeout", "d"), ("cancel", "c"))}

    def seed(self, work, image, setup):
        hashes = {}
        for name, variant in PROBES.items():
            if self.replay and variant not in ("IPC_CLIENT", "IPC_SERVER"):
                continue
            path = work / name
            flags = [f"-D{variant}"]
            if self.replay:
                flags.append("-DIPC_DIAGNOSTICS")
            if self.tails:
                flags.append("-DIPC_TAILS")
            if self.metadata.get("park"):
                flags.append("-DIPC_PARK")
            if self.metadata.get("terminals"):
                flags.append("-DIPC_TERMINALS")
            if variant == "IPC_CLIENT":
                flags.append(f"-DIPC_LOAD_SECONDS={self.metadata['load_seconds']}")
            setup("cc", "-Wall", "-Wextra", "-Werror", "-O2", "-nostdlib", "-static",
                  "-no-pie", "-fno-stack-protector", "-Wl,--build-id=none",
                  *flags, "tools/tests/syscall-ipc-bench.c", "-o", str(path))
            if variant == "HELIOS":
                setup("bash", "tools/stamp_helios_elf.sh", str(path))
            setup("mcopy", "-i", str(image), str(path), f"::{name}")
            hashes[name] = file_hash(path)
        for case, pipeline in self.pipelines.items():
            script = work / f"{case}.sh"
            script.write_text(pipeline + "\n")
            setup("mcopy", "-i", str(image), str(script), f"::{script.name}")
        self.metadata["probe_sha256"] = hashes
        (work / "metadata.json").write_text(json.dumps(self.metadata, indent=2) + "\n")

    def boot(self, work, read, guest, started):
        pass

    def session(self, work, read, guest, started, login_started, command):
        cases = (
            ("native-idle", "/mnt/pid-native", (0, 1, 4, 5), (0, 1)),
            ("helios-idle", "/mnt/pid-helios", (2, 3, 4, 5), (0, 1)),
            ("ipc", "/bin/sh /mnt/ipc.sh", (8, 9), (0,)),
            ("native-loaded", "/bin/sh /mnt/native-loaded.sh",
             (0, 1, 4, 5), (0, 1)),
            ("helios-loaded", "/bin/sh /mnt/helios-loaded.sh",
             (2, 3, 4, 5), (0, 1)),
        )
        results = {}
        if self.replay:
            cases = [(case, f"/bin/sh /mnt/{case}.sh", (8, 9), (0,))
                     for case in self.pipelines]
        for case, invocation, workloads, workers in cases:
            offset = len(read())
            command(invocation, timeout=150)
            serial = read()[offset:]
            rows = collect(serial)
            if case in self.pipelines:
                for probe in ("ipc-echo", "ipc-send"):
                    exits = re.findall(
                        rf"process_mark_finished pid=\d+ name='{probe}' reason=exit code=(\d+)",
                        serial,
                    )
                    if exits != ["0"]:
                        raise RuntimeError(f"{case}: unexpected {probe} exit results: {exits}")
            report = work / "results.json"
            if self.metadata.get("terminals"):
                terminal = re.findall(r"\[IPC-TERMINAL\] (\d+)", serial)
                allowed = {"close": (10,), "timeout": (8,), "cancel": (8, 9)}
                if len(terminal) != 1 or int(terminal[0]) not in allowed[case]:
                    raise RuntimeError(f"{case}: invalid terminal receipt: {terminal}")
                results[case] = {"terminal_status": int(terminal[0])}
                report.write_text(json.dumps(results, indent=2) + "\n")
                continue
            results[case] = {"samples": rows}
            report.write_text(json.dumps(results, indent=2) + "\n")
            results[case]["summary"] = summarize(rows, workloads, workers, case.endswith("-loaded"))
            if self.metadata.get("lock_trace"):
                pattern = (r"\[IPC-LOCK\] cpu=(\d+) seq=(\d+) status=(\d+) endpoints=(\d+) "
                           r"caps=(\d+) sw=(\d+) sh=(\d+) bw=(\d+) bh=(\d+) lookup=(\d+) bracket=(\d+)")
                keys = "cpu seq status endpoints caps scheduler_wait scheduler_hold broker_wait broker_hold lookup bracket".split()
                locks = [dict(zip(keys, map(int, match))) for match in re.findall(pattern, serial)]
                if (set(row["seq"] for row in locks) != set(range(512, 10241, 512))
                        or any(row["status"] != 3 for row in locks)):
                    raise RuntimeError(f"{case}: incomplete call admission trace")
                results[case]["lock_samples_ticks"] = locks
                results[case]["lock_medians_ticks"] = {
                    key: statistics.median(row[key] for row in locks) for key in keys[3:]
                }
                interval = r"(None|Some\(\d+\))"
                stages = re.findall(r"\[IPC-TRANSIT\] seq=(\d+) dispatch=(\d+) enqueue_receive="
                                    + interval + " reply_wake=" + interval + " wake_return=" + interval,
                                    serial)
                if sorted(int(row[0]) for row in stages) != list(range(256, 10241, 512)):
                    raise RuntimeError(f"{case}: incomplete transit trace")
                results[case]["transit_samples_ticks"] = [
                    dict(seq=int(seq), dispatch=int(dispatch), **{
                        key: None if value == "None" else int(value[5:-1])
                        for key, value in zip(("enqueue_receive", "reply_wake", "wake_return"), durations)
                    }) for seq, dispatch, *durations in stages
                ]
            if self.replay:
                transitions = re.findall(r"\[IPC-REPLAY\] (server|client) (\d+) (\d+)(?: (\d+))?", serial)
                if sorted(role for role, *_ in transitions) != ["client", "server"]:
                    raise RuntimeError(f"{case}: missing or duplicate replay witnesses: {transitions}")
                for role, attempts, yields, immediate in transitions:
                    immediate = int(immediate or 0)
                    if (immediate > 0) != (case == "park"):
                        raise RuntimeError(f"{case}: {role} immediate retries={immediate}")
                    completed = int(attempts) - int(yields) - immediate
                    if completed != 2 * (SAMPLES + 1) * 512 + 1:
                        raise RuntimeError(f"{case}: {role} completed {completed} operations")
                    results[case][role] = dict(attempts=int(attempts), yields=int(yields),
                                               completed=completed, immediate=immediate)
            if self.tails:
                results[case]["intervals"] = tail_intervals(serial)
            report.write_text(json.dumps(results, indent=2) + "\n")

        if self.metadata.get("lock_trace"):
            ticks = re.findall(r"\[IPC-TICK\] slots=(\d+) calls=1 receives=0 median=(\d+) p99=(\d+) bracket=(\d+)", read())
            if len(ticks) != 2 or int(ticks[0][0]) >= int(ticks[1][0]):
                raise RuntimeError(f"Incomplete sparse tick fixture: {ticks}")
            for marker in ("IPC deadline wake/race/late reply: OK", "IPC SMP terminal-state stress: 64 iterations OK"):
                if marker not in read():
                    raise RuntimeError(f"Missing guest witness: {marker}")
            results["tick_samples"] = [dict(zip(("slots", "median", "p99", "bracket"), map(int, row)))
                                       for row in ticks]
            cleanup = re.findall(r"\[IPC-CLEANUP\] entries=(\d+) bytes=(\d+) ticks=(\d+)", read())
            if ([int(row[0]) for row in cleanup] != [1, 16]
                    or any(int(size) <= 0 or int(ticks) <= 0 for _, size, ticks in cleanup)):
                raise RuntimeError(f"Incomplete abandoned VFS cleanup samples: {cleanup}")
            results["vfs_cleanup"] = [dict(zip(("entries", "bytes", "ticks"), map(int, row)))
                                      for row in cleanup]
            report.write_text(json.dumps(results, indent=2) + "\n")


def tail_intervals(serial):
    matches = re.findall(r"\[IPC-TAIL\] (server|client) ((?:\d+ ){7}\d+)", serial)
    groups = {}
    for role, fields in matches:
        kind, index, cpu, last_cpu, epoch, last_epoch, start, end = map(int, fields.split())
        if kind not in (0, 1, 2):
            raise RuntimeError(f"Unexpected interval: {fields}")
        name = (("call" if role == "client" else "receive"), "yield", "empty")[kind]
        rows = groups.setdefault(f"{role}-{name}", {})
        if index in rows:
            raise RuntimeError(f"Duplicate {role} interval: {fields}")
        rows[index] = (cpu, last_cpu, epoch, last_epoch, start, end)
    if len(groups) != 6:
        raise RuntimeError(f"Incomplete interval groups: {list(groups)}")
    report = {}
    for name, rows in groups.items():
        if sorted(rows) != list(range(256)):
            raise RuntimeError(f"Incomplete interval series: {name}")
        values = sorted(end - start for cpu, last_cpu, epoch, last_epoch, start, end
                        in rows.values() if cpu == last_cpu and epoch and epoch == last_epoch
                        and end >= start)
        report[name] = {"accepted": len(values), "rejected": len(rows) - len(values)}
        if len(values) >= 100:
            report[name].update({f"p{percent}_ns": values[math.ceil(percent * len(values)/100) - 1]
                                 for percent in (50, 95, 99)})
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf", type=Path, help="release kernel ELF")
    parser.add_argument("work", type=Path, help="new results directory")
    parser.add_argument("--cpus", type=int, choices=(1, 2, 4), action="append")
    parser.add_argument("--accelerator", choices=("tcg", "kvm"), default="tcg")
    parser.add_argument("--replay", action="store_true",
                        help="count client/server retries with 0, 256, then 0 extra endpoints")
    parser.add_argument("--tails", action="store_true",
                        help="measure individual waits using a debug fastlane_measurement_test ELF")
    parser.add_argument("--lock-trace", action="store_true",
                        help="validate lock and sparse tick samples from ipc_performance_trace")
    parser.add_argument("--park", action="store_true",
                        help="compare yielding with one immediate retry on an ipc_park_experiment ELF")
    parser.add_argument("--terminals", action="store_true",
                        help="exercise peer exit, expiry with late reply, and cancel racing a deadline")
    parser.add_argument("--load-seconds", type=int, default=15,
                        help="minimum guest seconds of IPC traffic per loaded case")
    parser.add_argument("--kernel-revision", required=True, help="source revision of the supplied ELF")
    parser.add_argument("--kernel-features", required=True, help="feature set of the supplied ELF")
    args = parser.parse_args()
    if sum((args.replay, args.park, args.lock_trace, args.tails, args.terminals)) > 1:
        parser.error("choose one diagnostic mode per boot")
    if not 0 < args.load_seconds <= (2**64 - 1) // 10**9:
        parser.error("--load-seconds must be positive and fit in unsigned nanoseconds")
    args.work.mkdir()
    metadata = {
        "profile": "debug" if args.tails else "release",
        "kernel_revision": args.kernel_revision,
        "kernel_features": args.kernel_features,
        "kernel_sha256": file_hash(args.elf),
        "accelerator": args.accelerator,
        "cpu_model": "max",
        "qemu_version": subprocess.check_output(
            ["qemu-system-x86_64", "--version"], text=True
        ).splitlines()[0],
        "sample_unit": "batch",
        "replay": args.replay or args.tails or args.lock_trace or args.park or args.terminals,
        "terminals": args.terminals,
        "park": args.park,
        "lock_trace": args.lock_trace,
        "tails": args.tails,
        "load_seconds": args.load_seconds,
    }
    for cpus in dict.fromkeys(args.cpus or (1, 2)):
        if file_hash(args.elf) != metadata["kernel_sha256"]:
            raise RuntimeError("Kernel ELF changed between measurements")
        run(args.elf, args.work / f"{cpus}cpu", cpus, False, login_shutdown_only=True,
            supported_state=True, measurements=Measurements(dict(metadata, cpus=cpus)))


if __name__ == "__main__":
    main()
