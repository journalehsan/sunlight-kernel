import unittest

from gpu_comp_settlement import reconcile


LIFECYCLE = """[05I-ENDPOINT] open vm=40 endpoint=5
[05I-CAP] publish vm=40 endpoint=5 token=10
[05I-SHM] create token=20 pid=4 vm=40 va=4096 pages=40 views=1
[05I-SHM] map token=20 pid=7 vm=70 va=8192 pages=40 views=2
[05I-DMA] allocate vm=40 id=1 base=4096 pages=40
[05I-REPLY] defer vm=40 token=100 endpoint=5 caller=7 incarnation=70 call=2 detail=600
[05I-REPLY] withdraw vm=40 token=100 endpoint=5 caller=7 incarnation=70 call=2 detail=0
[05I-CAP] revoke vm=40 endpoint=5 token=10
[05I-ENDPOINT] revoke vm=40 endpoint=5
[05I-SHM] unmap token=20 pid=4 vm=40 va=4096 pages=40 views=1
[05I-DMA] reclaim vm=40 id=1 base=4096 pages=40 recovery=true issued=22 completed=22 result=Ok(())
[05I-SHM] unmap token=20 pid=7 vm=70 va=8192 pages=40 views=0
[05I-SHM] reclaimed token=20 pages=40 views=0
[05I-ENDPOINT] open vm=50 endpoint=6
[05I-CAP] publish vm=50 endpoint=6 token=11
[05I-DMA] allocate vm=50 id=1 base=4096 pages=40
[05I-DMA] reclaim vm=50 id=1 base=4096 pages=40 recovery=false issued=22 completed=22 result=Ok(())
[ACPI] Writing S5
"""


class Settlement(unittest.TestCase):
    def test_vm_generation_allows_reuse_after_confirmed_retirement(self):
        result = reconcile(LIFECYCLE)
        self.assertEqual(result["status"], "PASS", result["errors"])
        self.assertEqual(result["recovered"], [("40", "1")])
        self.assertEqual(result["classes"]["dma"]["final"], 0)
        self.assertEqual(result["classes"]["grants"]["final"], 1)

    def test_matching_totals_cannot_hide_wrong_retirement_identity(self):
        result = reconcile(LIFECYCLE.replace("reclaim vm=40 id=1", "reclaim vm=50 id=1"))
        self.assertEqual(result["status"], "FAIL")
        self.assertTrue(any("mismatched dma retirement" in error for error in result["errors"]))

    def test_owner_unmap_does_not_prove_backing_reclamation(self):
        result = reconcile(LIFECYCLE.replace("[05I-SHM] reclaimed token=20 pages=40 views=0\n", ""))
        self.assertIn("unsettled shm: 1", result["errors"])

    def test_cancellation_cannot_consume_same_reply_twice(self):
        result = reconcile(LIFECYCLE.replace(
            "[05I-CAP] revoke", "[05I-REPLY] complete vm=40 token=100 endpoint=5 "
            "caller=7 incarnation=70 call=2 detail=0\n[05I-CAP] revoke"
        ))
        self.assertEqual(result["status"], "FAIL")
        self.assertTrue(any("mismatched reply retirement" in error for error in result["errors"]))


if __name__ == "__main__":
    unittest.main()
