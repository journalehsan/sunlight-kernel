"""Hosted closure regressions. Optional argument selects the frozen model."""
from pathlib import Path
import runpy
import sys
import unittest

model = Path(__file__).with_name("usb_11c_4g1.py")
if __name__ == "__main__" and sys.argv[1:2] and sys.argv[1].endswith(".py"):
    model = Path(sys.argv.pop(1))
api = runpy.run_path(str(model))
Table, granted, LIMIT = (api[name] for name in ("Table", "granted", "LIMIT"))


class ClosureTests(unittest.TestCase):
    def check_unproven(self, row):
        self.assertTrue(row.closed)
        self.assertFalse(row.proof)
        self.assertFalse(row.drained())
        self.assertFalse(row.enter(row.scope))
        self.assertEqual(row.message(row.key(), "status", row.last), (False, False))

    def test_status_cannot_upgrade_missing_proof(self):
        for now in (None, 0, 300001, 300002):
            with self.subTest(now=now):
                row = granted()
                row.close(False)
                self.assertEqual(row.message(row.key(), "status", now), (False, False))
                self.check_unproven(row)

    def test_pending_decision(self):
        for start, now in ((1, None), (1, 0), (1, 60001), (LIMIT - 60000, LIMIT - 59999)):
            with self.subTest(now=now):
                row = Table().reserve(now=start)
                self.assertFalse(row.message(row.key(), "decision", now))
                self.check_unproven(row)

    def test_failed_commit_and_section_exit(self):
        for now in (None, 0, 300001, 300002):
            with self.subTest(now=now):
                row = granted()
                self.assertTrue(row.enter(row.scope))
                self.assertFalse(row.commit(row.scope, now))
                row.section = False
                self.check_unproven(row)
                self.assertEqual((row.consumed, row.allocations, row.requests), (0, 0, {}))

    def test_expired_capacity_requires_proof(self):
        table = Table()
        rows = [table.reserve(i) for i in range(64)]
        self.assertIsNone(table.reserve(64, 60000))
        for row in rows:
            self.check_unproven(row)
        rows[0].close(True)
        self.assertIsNotNone(table.reserve(64, 60001))
        self.assertEqual(table.rows[:-1], rows[1:])

    def test_spent_requires_proof_then_exit_then_settlement(self):
        row = granted()
        self.assertTrue(row.enter(row.scope))
        self.assertTrue(row.commit(row.scope))
        row.close(False)
        self.assertEqual(row.message(row.key(), "status", None), (False, False))
        self.assertFalse(row.proof)
        row.close(True)
        self.assertEqual(row.message(row.key(), "status", row.deadline), (False, False))
        row.section = False
        self.assertEqual(row.message(row.key(), "status", None), (True, False))


if __name__ == "__main__":
    unittest.main(verbosity=2)
