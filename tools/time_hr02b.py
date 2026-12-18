"""Offline qualification of bracketed shadow-clock diagnostics; never drives a clock."""
from dataclasses import dataclass
import unittest

PM_HZ = 3_579_545
MASK = (1 << 24) - 1


@dataclass(frozen=True)
class Sample:
    cpu: int
    before: int
    after: int
    pm: int


def compare(start, end, hz, *, single_wrap):
    if start.cpu != end.cpu or not single_wrap or hz <= 0:
        return "inconclusive"
    if any(not 0 <= sample.pm <= MASK for sample in (start, end)):
        return "reference unavailable"
    if start.after < start.before or end.after < end.before or end.before < start.after:
        return "backward"
    ticks = (end.pm - start.pm) & MASK
    inner = end.before - start.after
    outer = end.after - start.before
    if ticks < PM_HZ // 10:
        return "reference suspect" if inner >= hz // 10 and ticks == 0 else "inconclusive"
    if outer == 0:
        return "frozen"
    lower = inner * PM_HZ * 1_000_000
    upper = outer * PM_HZ * 1_000_000
    if lower > (ticks + 1) * hz * 1_000_500:
        return "fast or reference slow"
    if upper < (ticks - 1) * hz * 999_500:
        return "slow or reference fast"
    if lower < (ticks + 1) * hz * 999_500 or upper > (ticks - 1) * hz * 1_000_500:
        return "inconclusive"
    return "qualified"


def sync(low, high, hz):
    if hz <= 0 or low > high:
        return "inconsistent"
    if max(abs(low), abs(high)) * 1_000_000_000 < 500 * hz:
        return "qualified"
    if max(low, -high) * 1_000_000_000 > 500 * hz:
        return "excessive"
    return "inconclusive"


class Injection(unittest.TestCase):
    def test_reference_and_source(self):
        hz = 2_496_000_000
        start = Sample(0, 100, 100, MASK - 5)

        def check(cycles, ticks=PM_HZ, cpu=0, width=0, bounded=True):
            end = Sample(cpu, 100 + cycles, 100 + cycles + width, (start.pm + ticks) & MASK)
            return compare(start, end, hz, single_wrap=bounded)

        self.assertEqual(check(0), "frozen")
        self.assertEqual(check(0, 0), "inconclusive")
        self.assertEqual(check(-1), "backward")
        self.assertEqual(check(5 * hz), "fast or reference slow")
        self.assertEqual(check(hz * 999 // 1000), "slow or reference fast")
        self.assertEqual(check(hz, 0), "reference suspect")
        self.assertEqual(check(hz, PM_HZ * 2), "slow or reference fast")
        self.assertEqual(check(hz), "qualified")
        self.assertEqual(check(4 * hz, 4 * PM_HZ), "qualified")
        self.assertEqual(check(hz, width=hz), "inconclusive")
        self.assertEqual(check(hz, cpu=1), "inconclusive")
        self.assertEqual(check(8 * hz, 8 * PM_HZ, bounded=False), "inconclusive")
        self.assertEqual(compare(start, Sample(0, hz, hz, -1), hz, single_wrap=True),
                         "reference unavailable")

    def test_cpu_shift(self):
        self.assertEqual(sync(-100, 200, 10**9), "qualified")
        self.assertEqual(sync(900, 1200, 10**9), "excessive")
        self.assertEqual(sync(900, 200, 10**9), "inconsistent")
        self.assertEqual(sync(-1368, 1167, 2496000000), "inconclusive")


if __name__ == "__main__":
    unittest.main()
