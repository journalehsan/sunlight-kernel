import argparse
import json
import math
import re
import statistics
from pathlib import Path


PM_HZ = 3_579_545
PERIOD_MASK = 0xff_ffff
STATS = (
    "checks suspects inconclusive requests sent busy stale_claims ap_cycles "
    "ack_raw restored_raw confirmed_raw confirmed_ticks published bsp_cycles "
    "request_raw overdue_counts injection injection_raw injection_irq no_ack_raw "
    "stale_notifications tick_at_restore tick_at_confirm fresh_age_peak ap_gap_peak "
    "fixture_drop state heartbeat mailbox pending_deferrals deadline_msr_at_ack "
    "tsc_at_ack bsp_irq_at_ack injection_pending injection_remote stale_fixture"
).split()
EVENTS = "irq maintenance restores remote_ipis remote_doorbells ticks consumed rejected processed".split()


def pm_ms(end, start):
    return round(((end - start) & PERIOD_MASK) * 1000 / PM_HZ, 6) if end and start else None


def ranks(values):
    if not values:
        return None
    values = sorted(values)
    return dict(
        count=len(values), median=statistics.median(values),
        p95=values[math.ceil(.95 * len(values)) - 1],
        p99=values[math.ceil(.99 * len(values)) - 1], max=values[-1],
    )


def timings(serial, source_hz):
    measurements = {}
    for mode, duration, _, row in re.findall(r"E wait (\d+) (\d+) (\d+) (\[[0-9, ]+\])", serial):
        if int(duration) not in (100, 500, 1000, 5000, 16667):
            continue
        _, target, _, detection, ready, dispatch, returned, armed, _, cost, arrival = json.loads(row)
        fields = measurements.setdefault(mode, {}).setdefault(duration, {})
        for name, value in (
            ("program_ns", cost * 1e9 / source_hz if cost and source_hz else None),
            ("irq_lateness_ns", arrival - armed if arrival and armed else None),
            ("detection_overshoot_ns", detection - target if detection else None),
            ("ready_to_running_ns", dispatch - ready if dispatch >= ready > 0 else None),
            ("userspace_overshoot_ns", returned - target),
        ):
            if value is not None:
                fields.setdefault(name, []).append(value)
    return {
        mode: {duration: {metric: ranks(values) for metric, values in fields.items()}
               for duration, fields in durations.items()}
        for mode, durations in measurements.items()
    }


def run(path):
    result = json.loads(path.read_text())
    serial = path.with_name("serial.log").read_text(errors="replace")
    match = re.search(r"^\[HR2\] online=.*$", serial, re.M)
    result["source"] = match[0] if match else None
    match = re.search(r"^\[HR2\] cpu=0 .*\bhz: (\d+).*$", serial, re.M)
    result["caps"] = match[0] if match else None
    source_hz = int(match[1]) if match else None
    result["snapshots"] = {}
    for label, timestamp, backend, clock, pending, payload in re.findall(
        r"^C snap (\w+) (\d+) (\d+) (\d+) (\d+) (\[.*)$", serial, re.M
    ):
        arrays = re.findall(r"\[([0-9, ]+)(\]?)", payload)
        def fields(index, names):
            if index >= len(arrays):
                return {}
            values, complete = arrays[index]
            parts = values.split(",") if complete else values.split(",")[:-1]
            return dict(zip(names, (int(part) for part in parts if part.strip())))
        raw = fields(0, STATS)
        result["snapshots"][label] = dict(
            timestamp_ns=int(timestamp), backend=int(backend), clock_generation=int(clock),
            pending=int(pending), stats=raw, events=fields(1, EVENTS),
        )
    result["phase"] = [
        dict(interval_us=int(interval), elapsed_ns=int(end) - int(start), completed=int(count))
        for interval, start, end, count in re.findall(r"^C phase (\d+) (\d+) (\d+) (\d+)", serial, re.M)
    ]
    snap = result["snapshots"].get("post")
    if not snap:
        last = result["snapshots"].get("soak")
        if last and last["stats"].get("ack_raw"):
            snap = last
    if snap and snap["stats"].get("ack_raw"):
        stats = snap["stats"]
        result["recovery_ms"] = {
            "progress_to_request": round(stats["overdue_counts"] * 1000 / PM_HZ, 6),
            "injection_to_request": pm_ms(stats["request_raw"], stats["injection_raw"]),
            "request_to_ack": pm_ms(stats["ack_raw"], stats["request_raw"]),
            "ack_to_restored": pm_ms(stats["restored_raw"], stats["ack_raw"]),
            "injection_to_restored": pm_ms(stats["restored_raw"], stats["injection_raw"]),
            "injection_to_continued_maintenance": pm_ms(stats["confirmed_raw"], stats["injection_raw"]),
        }
        irq_at_ack = stats.get("bsp_irq_at_ack")
        result["irqs_between_injection_and_ack"] = (
            irq_at_ack - stats["injection_irq"] if irq_at_ack is not None and stats["injection"] else None
        )
    begin, end = (result["snapshots"].get(label) for label in ("admitted", "soak"))
    if begin and end and source_hz:
        span = (end["timestamp_ns"] - begin["timestamp_ns"]) / 1e9
        result["estimated_cpu_fraction"] = {
            key: (end["stats"][key] - begin["stats"][key]) / (source_hz * span)
            for key in ("ap_cycles", "bsp_cycles")
        }
    settled = re.search(r"^C settle (\[[0-9, ]+\]) (\[[0-9, ]+\]) (\d+)", serial, re.M)
    if settled:
        stats, resources = (json.loads(settled[index]) for index in (1, 2))
        result["settlement"] = dict(registered=stats[0], expired=stats[1], cancelled=stats[2],
                                    live_tokens=resources[-1], outstanding=int(settled[3]),
                                    scheduler_counters=stats, resource_counters=resources)
    result["performance"] = timings(serial, source_hz)
    result["unsupported"] = "HR done unsupported" in serial
    result["desktop_boot"] = result.get("desktop")
    result["native_exit"] = "HR done" in serial and result["status"] == "PASS"
    result["raw"] = str(path.parent)
    result["test_profile"] = next(iter(re.findall(r"^C start .*", serial, re.M)), None)
    result["observations"] = [
        line for line in serial.splitlines() if line.startswith(("[HR05C]", "C killed", "C ipc pairs"))
    ]
    if path.parent.name == "zero-tcg2":
        result["classification_note"] = "Harness named this run TCG; actual accelerator was KVM."
    if path.parent.name == "soak-pc4":
        result["classification_note"] = "Uncommanded demotion before injection, cause unresolved."
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path("target/time-hr-05c"))
    args = parser.parse_args()
    root = args.root
    attempts = {path.parent.name: run(path) for path in sorted(root.glob("*/results.json"))}
    tests = {}
    for path in sorted(root.glob("*.log")):
        source = path.read_text(errors="replace")
        counts = re.findall(r"test result: ok\. (\d+) passed; (\d+) failed", source)
        if counts:
            tests[path.stem] = sum(int(passed) for passed, _ in counts)
        elif path.stem == "detector" and re.search(r"^OK$", source, re.M):
            tests["detector"] = int(re.search(r"Ran (\d+) tests", source)[1])
    builds = {path.stem: str(path) for path in sorted(root.glob("*.pack"))}
    policy = dict(periodic="production default", lapic_oneshot="separate HR-05D candidate",
                  tsc_deadline="BLOCKED for production; diagnostics only")
    completed = [attempt for attempt in attempts.values() if attempt["status"] == "PASS"
                 and not attempt["unsupported"] and attempt.get("recovery_ms", {}).get(
                     "injection_to_continued_maintenance") is not None]
    totals = {key: sum(attempt["settlement"][key] for attempt in completed if attempt["settlement"])
              for key in ("registered", "expired", "cancelled", "outstanding", "live_tokens")}
    acceptance = {
        "A_detection": "Demonstrated for controlled missing events on admitted SMP KVM",
        "B_notification": "One fixed-vector IPI per demonstrated recovery; bounded no-ack control",
        "C_restoration": "Local periodic hardware readback and continued maintenance demonstrated",
        "D_deadline_identity": "Completed fixture reconciliation; failed attempts retained",
        "E_false_positives": "Open; initial sustained workload demoted without injection",
        "F_single_cpu": "Ineligible; no independently delivered recovery interrupt in this build",
        "G_oneshot": "Eligible for independent HR-05D qualification; not activated",
        "H_tsc_deadline": "BLOCKED for production",
    }
    print(json.dumps(dict(milestone="SUNLIGHT-TIME-HR-05C",
                          status="Diagnostic recovery demonstrated; production qualification incomplete",
                          policy=policy, acceptance=acceptance,
                          hr05d_ready={"lapic_oneshot_qualification": True, "tsc_deadline_selection": False},
                          evidence=str(root), host=tests, host_passes=sum(tests.values()),
                          recovery_passes=len(completed), recovery_settlement=totals,
                          recovery_latency_ms={field: ranks([
                              attempt["recovery_ms"][field] for attempt in completed
                              if attempt["recovery_ms"][field] is not None
                          ]) for field in (
                              "injection_to_request", "request_to_ack", "ack_to_restored",
                              "injection_to_restored", "injection_to_continued_maintenance",
                          )}, builds=builds, attempts=attempts), indent=2))


if __name__ == "__main__":
    main()
