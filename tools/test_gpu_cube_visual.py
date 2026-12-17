import unittest
from unittest.mock import patch
from tempfile import TemporaryDirectory
from pathlib import Path

from PIL import Image

from desktop_tty_ux_gate import Guest, ROOT
from test_gpu_cube import face_counts, matches, observe


class CubeVisualTests(unittest.TestCase):
    def setUp(self):
        self.image = Image.new("RGB", (1280, 800), (10, 18, 36))
        self.sprite = Image.open(ROOT / "assets/cursors/pointer.tga").convert("RGBA")

    def place(self, left, top):
        self.image.paste(self.sprite, (left - 3, top - 2), self.sprite)

    def test_pointer_at_clipped_origin(self):
        self.place(0, 0)
        self.assertEqual(Guest.locate_pointer(self.image), (0, 0))

    def test_split_hover_is_not_a_pointer(self):
        self.place(787, 280)
        self.image.paste((10, 18, 36), (480, 240, 802, 585))
        outside = self.image.crop((802, 240, 840, 320))
        self.place(788, 256)
        self.image.paste(outside, (802, 240))
        with self.assertRaises(RuntimeError):
            Guest.locate_pointer(self.image)

    def test_pointer_motion_cannot_animate_static_cube(self):
        self.image.paste((40, 191, 255), (550, 330, 680, 460))
        self.image.paste((171, 104, 255), (550, 280, 680, 330))
        for point in [(640, 400), (664, 424)]:
            frame = self.image.copy()
            self.place(*point)
            self.assertEqual(Guest.locate_pointer(self.image), point)
            counts = face_counts(self.image, self.image.size)
            self.assertTrue(matches(counts, "open2"))
            self.assertFalse(matches(counts, "motion2"))
            self.assertFalse(matches(counts, "closed2"))
            self.image = frame

    def test_unrelated_desktop_colors_do_not_count(self):
        self.image.paste((255, 72, 96), (0, 0, 200, 200))
        self.image.paste((171, 104, 255), (0, 200, 200, 400))
        self.assertFalse(matches(face_counts(self.image, self.image.size), "motion"))

    def test_wrong_geometry(self):
        with self.assertRaises(ValueError):
            face_counts(self.image, (800, 600))

    def test_missing_pointer_times_out_with_evidence(self):
        self.image.paste("white", (0, 0, 1280, 800))
        with TemporaryDirectory() as folder, patch("test_gpu_cube.capture", return_value=self.image), \
                patch("test_gpu_cube.time.monotonic", side_effect=[0, 1, 7]):
            with self.assertRaisesRegex(RuntimeError, "closed0: .*pointer=None"):
                observe(Path(folder), "closed0", self.image.size)
            self.assertTrue((Path(folder) / "closed0-failure.png").exists())


if __name__ == "__main__":
    unittest.main()
