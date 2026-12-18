import unittest
from health import observations


class HealthTests(unittest.TestCase):
    boot = "[KBUILD] v=1 build=aaaa profile=release features=none\n"
    cpu = ("[KHEALTH] v=1 phase=shutdown cpu=0 tick=0 last_timer=0 switches=0 "
           "source=ticks event=lapic-periodic\n")

    def test_artifact_and_missing_observation_are_independent(self):
        data = self.boot + self.cpu
        self.assertTrue(observations(data, "aaaa", 1)["shutdown_observations_complete"])
        wrong = observations(data, "bbbb", 2)
        self.assertFalse(wrong["artifact_match"])
        self.assertFalse(wrong["shutdown_observations_complete"])
        self.assertEqual(wrong["guest_state"], "no-fault-observed")
        self.assertFalse(observations(data + self.cpu, "aaaa", 2)["shutdown_observations_complete"])

    def test_fault_dominates_later_progress_without_inventing_delivery(self):
        data = self.boot + (
            "HR06-TX v=1 id=30016 stamp=4 stage=submit\n"
            "[KCRASH] v=1 kind=general-protection vector=13 ring=0\n"
            "HR06-TX v=1 id=30016 stamp=4 stage=timeout\n"
            "HR06-TX v=1 id=30016 stamp=9 stage=submit\n"
            "HR06-TX v=1 id=30016 stamp=9 stage=delivered\n"
            "HR06-TX v=1 id=30016 stamp=9 stage=reply-complete\n"
        ) + self.cpu
        result = observations(data, "aaaa", 1)
        self.assertEqual(result["guest_state"], "faulted")
        self.assertEqual([[item["stage"] for item in row["stages"]]
                          for row in result["transactions"]],
                         [["submit", "timeout"], ["submit", "delivered", "reply-complete"]])

    def test_cancellation_is_distinct_from_closure(self):
        data = ("HR06-TX v=1 id=555 stamp=10 stage=peer-closed\n"
                "HR06-TX v=1 id=556 stamp=10 stage=cancelled\n")
        result = observations(data, "aaaa", 1)
        self.assertEqual([item["stages"][0]["stage"] for item in result["transactions"]],
                         ["peer-closed", "cancelled"])


if __name__ == "__main__":
    unittest.main()
