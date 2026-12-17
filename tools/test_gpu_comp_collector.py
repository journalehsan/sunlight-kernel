import io
import unittest

from gpu_comp_collector import CAPACITY, ROW, Incomplete, drain, is_guest, verdict


class CollectorTests(unittest.TestCase):
    def test_version_query_does_not_start_sampler(self):
        binary = "/usr/bin/qemu-system-x86_64"
        self.assertFalse(is_guest([binary, "--version"]))
        self.assertTrue(is_guest([binary, "-cdrom", "test.iso"]))

    def read(self, head, records, final=True):
        data = head.to_bytes(8, "little") + records
        stream = io.BytesIO()
        seen = drain(lambda count, offset: data[offset:offset+min(count, 7)],
                     0, 0, stream, final)
        return seen, stream.getvalue()

    def test_fragmented_reads(self):
        record = ROW.pack(1, 2, 3, 4, 5, 6, 7, 8)
        self.assertEqual(self.read(1, record), (1, record))

    def test_incomplete_publication(self):
        self.assertEqual(self.read(1, bytes(64), False), (0, b""))
        with self.assertRaises(Incomplete):
            self.read(1, bytes(64))

    def test_truncated_tail(self):
        with self.assertRaises(Incomplete):
            self.read(1, bytes(63))

    def test_lost_prefix_or_interior(self):
        for head, data in [(CAPACITY+1, b""), (2, ROW.pack(3, *([0]*7))*2)]:
            with self.assertRaises(Incomplete):
                self.read(head, data)

    def test_terminal_states(self):
        for expected, inputs in [
            ("PASS", (0, "COMPLETE", False, True)),
            ("GUEST_FAILURE", (1, "COMPLETE", True, False)),
            ("COLLECTOR_FAILURE", (0, "ERROR", False, True)),
            ("HOST_INTERRUPTION", (-15, "INCOMPLETE", False, False)),
            ("INCOMPLETE", (0, "COMPLETE", False, False)),
            ("INCOMPLETE", (0, "INCOMPLETE", False, True)),
        ]:
            self.assertEqual(verdict(*inputs), expected)


if __name__ == "__main__":
    unittest.main()
