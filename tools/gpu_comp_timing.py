"""Correlate COMP-05 ring records with host observations, without a clock offset."""
from bisect import bisect_left
from math import ceil


def distribution(values):
    ordered = sorted(values)
    if not ordered:
        return None
    return [len(ordered), *(ordered[ceil(len(ordered) * fraction) - 1]
                            for fraction in (.5, .95, .99, 1))]


class Correlation:
    def __init__(self, samples):
        self.samples = [sample for sample in samples if sample[6]]
        self.heads = [[sample[6][cpu][1] for sample in self.samples] for cpu in range(4)]
        self.published = list(zip(*(sample[2] for sample in self.samples)))
        for reservations, published in zip(self.heads, self.published):
            if any(head > following or seen > following or seen > later
                   for head, following, seen, later in
                   zip(reservations, reservations[1:], published, published[1:])):
                raise ValueError("discontinuous reservation or publication")

    def bracket(self, event):
        guest_ns, cpu, sequence = event[:3]
        before = bisect_left(self.heads[cpu], sequence) - 1
        after = bisect_left(self.published[cpu], sequence)
        if before < 0 or after == len(self.samples):
            return None
        lower = self.samples[before][6][cpu][0]
        upper = self.samples[after][1]
        if lower > upper:
            raise ValueError("non-monotonic host clock")
        return guest_ns, lower, upper

    def accounting(self, left, right):
        first = bisect_left(self.published[left[1]], left[2])
        last = bisect_left(self.heads[right[1]], right[2]) - 2
        if last <= first:
            return None
        start, end = self.samples[first], self.samples[last]
        result = {}
        for tid, record in start[3].items():
            final = end[3].get(tid)
            if not final or final[0] != record[0] or len(final[1]) != 3 or len(record[1]) != 3:
                continue
            delta = [int(new) - int(old) for old, new in zip(record[1], final[1])]
            if min(delta) < 0:
                continue
            result[tid] = [record[0], *delta]
        return dict(host_window=[start[0], end[1]], counters=result)
