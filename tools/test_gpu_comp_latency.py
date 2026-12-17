"""Measure isolated animated cube draws at each real resize geometry."""
import argparse
import json
from pathlib import Path
import re
import time

import test_gpu_resize
from test_gpu_resize import Resize, SIZES, require
from gpu_comp_timing import distribution


def read_cpu(guest):
    stat = Path(f"/proc/{guest.process.pid}/stat").read_text().rsplit(")", 1)[1].split()
    status = Path(f"/proc/{guest.process.pid}/status").read_text()
    return {
        "host_s": time.monotonic(),
        "qemu_user_ticks": int(stat[11]),
        "qemu_system_ticks": int(stat[12]),
        "qemu_rss_pages": int(stat[21]),
        "qemu_peak_rss_kb": int(re.search(r"VmHWM:\s+(\d+)", status)[1]),
    }


def records(serial, kind):
    return [dict(pair.split("=", 1) for pair in row.split())
            for row in re.findall(rf"^\[05I-{kind}\] (.+)$", serial, re.M)]


def decode(serial):
    frequency = int(re.search(r"TSC calibrated ~(\d+) Hz", serial)[1])
    loops = {sample["key"]: sample for sample in records(serial, "LOOP")}
    windows = {}
    for sample in records(serial, "FRAME"):
        windows.setdefault((sample["win"], sample["key"].rsplit("/", 1)[0]), []).append(sample)
    durations = {}
    for group in windows.values():
        for index, sample in enumerate(group):
            phase = "warmup" if index < 3 or sample["replacement"] == "true" else "steady"
            epoch, handle, seq = sample["key"].split("/")
            entry = dict(sample, epoch=int(epoch), handle=int(handle), seq=int(seq), phase=phase)
            entry["latency_ms"] = (int(sample["end"]) - int(sample["start"])) * 1000 / frequency
            entry["acquire_ms"] = (int(sample["reply"]) - int(sample["acquire"])) * 1000 / frequency
            entry["draw_tick_ms"] = int(sample["draw_tick"])
            if loop := loops.get(sample["key"]):
                for field in ("turns", "timed", "empty"):
                    entry[field] = int(loop[field])
                entry["checks"] = int(loop.get("checks", loop["turns"]))
                for field in ("timed_cycles", "advance", "receive", "peak_receive"):
                    entry[f"{field}_ms"] = int(loop[field]) * 1000 / frequency
            durations.setdefault(sample["size"], []).append(entry)
    stats = {}
    for size, entries in durations.items():
        stats[size] = {}
        for phase in ("steady", "warmup"):
            subset = [row for row in entries if row["phase"] == phase]
            stats[size][phase] = {
                field: distribution([row[field] for row in subset if field in row])
                for field in ("latency_ms", "draw_tick_ms", "acquire_ms", "turns", "checks", "timed", "empty",
                              "timed_cycles_ms", "advance_ms", "receive_ms", "peak_receive_ms")
            }
            pairs = [(left, right) for left, right in zip(subset, subset[1:])
                     if (left["win"], left["epoch"], left["handle"])
                     == (right["win"], right["epoch"], right["handle"])]
            elapsed = sum(int(right["end"]) - int(left["end"]) for left, right in pairs)
            stats[size][phase]["delivered_per_s"] = (
                sum(right["seq"] - left["seq"] for left, right in pairs) * frequency / elapsed
                if elapsed else None
            )
    return dict(tsc_hz=frequency, distributions=stats, samples=durations)


def run(iso, out, cpus, fixed=False, settlement=False):
    out.mkdir(parents=True, exist_ok=False)
    test_gpu_resize.args = argparse.Namespace(stress=False)
    guest = Resize(iso, out, offline=True, gpu_trace=True, rendernode="/dev/dri/renderD128",
                   optical_firmware=False, vnc_capture=True, cpus=cpus)
    result = {"status": "FAIL"}
    try:
        guest.wait("[TTY]  Login screen ready", timeout=180)
        time.sleep(3)
        guest.key("ret")
        guest.type("root\n")
        for marker in ("[SESSION] switched to F2 GraphicalDesktop", "[DISPLAY] gpu_set_scanout OK",
                       "[GPU-COMP] registered ready", "[VORTEX] wallpaper decode ok"):
            guest.wait(marker)
        guest.size = tuple(map(int, re.search(r"compositor size (\d+)x(\d+)", guest.read()).groups()))
        guest.center = tuple((axis - 320) // 2 for axis in guest.size)
        guest.close_target = (guest.center[0] + 308, guest.center[1] + 12)
        result["idle"] = [read_cpu(guest)]
        time.sleep(3)
        result["idle"].append(read_cpu(guest))
        origin = guest.cube(1)
        if not fixed:
            origin = guest.drag(origin, (115, 90))
        result["geometry"] = {}
        previous = (320, 320)
        for size in ([(320, 320)] if fixed else SIZES):
            if not fixed:
                for _ in range(3):
                    guest.drag_size(origin, previous, [size])
                    previous = tuple(map(int, guest.commits()[-1][-2:]))
                    if previous == size:
                        break
                require(previous == size, f"resize released at {previous}, expected {size}")
            start = read_cpu(guest)
            key = "x".join(map(str, size))
            count = guest.read().count(f"size={key} replacement=")
            goal = count + 22
            deadline = time.monotonic() + 12
            while guest.read().count(f"size={key} replacement=") < goal:
                require(time.monotonic() < deadline, f"insufficient frame samples for {key}")
                time.sleep(.2)
            result["geometry"][key] = [start, read_cpu(guest)]
        guest.close_cube(1)
        require("frame failed" not in guest.read(), "native frame failure")
        rendered, presented = map(int, re.search(r"rendered=(\d+) draw_ms=\d+ presented=(\d+)",
                                                  guest.read()).groups())
        require(rendered == presented, "rendered frames were lost before redraw")
        result["delivered"] = presented
        guest.switch("f1")
        time.sleep(1)
        guest.type("root")
        guest.key("tab")
        guest.key("spc")
        guest.key("ret")
        guest.wait("[TTY]  Built-in shell ready")
        guest.type("shutdown\n")
        guest.wait("[ACPI] Writing S5", timeout=20)
        if settlement:
            from gpu_comp_settlement import reconcile
            ledger = reconcile(guest.read(), (out / "gpu.trace").read_text())
            (out / "settlement.json").write_text(json.dumps(ledger, indent=2))
            require(ledger["status"] == "PASS", "desktop settlement")
        result["status"] = "PASS"
    except Exception as error:
        result["error"] = str(error)
        raise
    finally:
        guest.close()
        (out / "result.json").write_text(json.dumps(result, indent=2))
        if "[05I-FRAME]" in guest.read():
            (out / "timing.json").write_text(json.dumps(decode(guest.read()), indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--cpus", type=int, default=2, choices=(1, 2, 4))
    parser.add_argument("--fixed-320", action="store_true")
    parser.add_argument("--settlement", action="store_true")
    args = parser.parse_args()
    run(args.iso, args.out, args.cpus, args.fixed_320, args.settlement)
