import unittest

from gpu_comp_timing import Correlation


def sample(stamp, reserved, published):
    return [stamp, stamp + 9, [published] * 4,
            {"42": ["CPU 0/KVM", [stamp, stamp * 2, 1], "R"]},
            [], {}, [[stamp + 1, reserved, stamp + 2]] * 4]


class TimingTests(unittest.TestCase):
    def test_unpublished_reservation_extends_uncertainty(self):
        clock = Correlation([sample(10, 0, 0), sample(20, 1, 0), sample(30, 1, 1)])
        self.assertEqual(clock.bracket((900, 0, 1)), (900, 11, 39))

    def test_no_extrapolation(self):
        clock = Correlation([sample(10, 1, 1), sample(20, 2, 1)])
        self.assertIsNone(clock.bracket((900, 0, 1)))
        self.assertIsNone(clock.bracket((901, 0, 2)))
        self.assertIsNone(clock.accounting((900, 0, 1), (901, 0, 2)))

    def test_counter_reads_precede_final_reservation(self):
        clock = Correlation([sample(index * 10, index, index) for index in range(6)])
        self.assertEqual(clock.accounting((900, 0, 1), (910, 0, 5))["counters"]["42"],
                         ["CPU 0/KVM", 20, 40, 0])

    def test_rejects_reset(self):
        with self.assertRaises(ValueError):
            Correlation([sample(10, 2, 2), sample(20, 0, 0)])
