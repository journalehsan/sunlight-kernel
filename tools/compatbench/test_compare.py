import copy
import unittest

from compare import WORKLOADS, compare


def report(guest, duration):
    return {
        "schema": 1,
        "guest": guest,
        "binary_sha256": "a" * 64,
        "architecture": "x86_64",
        "warmups": 2,
        "sample_count": 3,
        "observed_clock_step_ns": 20,
        "workloads": {
            name: {"ops_per_batch": 2, "samples_ns": [duration] * 3, "status": "ok"}
            for name in WORKLOADS
        },
    }


class ScoreTests(unittest.TestCase):
    def setUp(self):
        self.alpine = report("alpine", 4_000_000)
        self.helios = report("helios", 4_000_000)

    def scores(self):
        return compare([self.alpine], [self.helios])

    def test_parity(self):
        rows, overall = self.scores()
        self.assertAlmostEqual(overall, 100)
        self.assertEqual(rows["ipc"]["score"], 100)

    def test_direction_geometric_mean_and_cpu_exclusion(self):
        for name, duration in zip(WORKLOADS, (16_000_000, 2_000_000, 4_000_000, 8_000_000)):
            self.helios["workloads"][name]["samples_ns"] = [duration] * 3
        rows, overall = self.scores()
        self.assertEqual([row["score"] for row in rows.values()], [25, 200, 100, 50])
        self.assertAlmostEqual(overall, 100)

    def test_missing_unsupported_mismatched_and_short_workloads(self):
        original = copy.deepcopy(self.helios)
        for row in (None, {"status": "unsupported", "ops_per_batch": 2},
                    {"status": "ok", "ops_per_batch": 3, "samples_ns": [4_000_000] * 3},
                    {"status": "ok", "ops_per_batch": 2, "samples_ns": [10] * 3}):
            with self.subTest(row=row):
                self.helios = copy.deepcopy(original)
                if row is None:
                    del self.helios["workloads"]["ipc"]
                else:
                    self.helios["workloads"]["ipc"] = row
                rows, overall = self.scores()
                self.assertIsNone(overall)
                self.assertIsNone(rows["ipc"]["score"])
                self.assertEqual(rows["syscall"]["score"], 100)
                self.assertIsNotNone(rows["ipc"]["alpine"])

    def test_one_guest_keeps_baseline_timings(self):
        rows, overall = compare([self.alpine], [])
        self.assertIsNone(overall)
        self.assertIsNone(rows["ipc"]["score"])
        self.assertEqual(rows["ipc"]["alpine"], (2_000_000, 0))

    def test_pooled_rounds(self):
        a2 = report("alpine", 2_000_000)
        h2 = report("helios", 4_000_000)
        rows, overall = compare([self.alpine, a2], [self.helios, h2])
        self.assertEqual(rows["syscall"]["alpine"], (1_500_000, 1_000_000))
        self.assertAlmostEqual(overall, 75)

    def test_hash_mismatch_rejected(self):
        self.helios["binary_sha256"] = "b" * 64
        with self.assertRaisesRegex(ValueError, "SHA-256"):
            self.scores()

    def test_median_and_iqr_use_raw_samples(self):
        self.helios["workloads"]["ipc"]["samples_ns"] = [6_000_000, 2_000_000, 4_000_000]
        rows, _ = self.scores()
        self.assertEqual(rows["ipc"]["helios"], (2_000_000, 1_000_000))


if __name__ == "__main__":
    unittest.main()
