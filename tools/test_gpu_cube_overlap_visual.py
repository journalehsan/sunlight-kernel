import unittest

from PIL import Image

from test_gpu_cube_overlap import CLEAR, CYAN, RED, Scene, difference, faces, transition


class OverlapTests(unittest.TestCase):
    def setUp(self):
        self.image = Image.new("RGB", (400, 400), CLEAR)
        self.image.paste(CYAN, (60, 60, 240, 240))
        self.scene = Scene.__new__(Scene)
        self.scene.record = lambda *args, **kwargs: None

    def test_one_pixel_bleed(self):
        damaged = self.image.copy()
        damaged.putpixel((245, 245), RED)
        with self.assertRaisesRegex(ValueError, "protected.*'changed': 1"):
            self.scene.exact("protected", self.image, damaged, (240, 240, 300, 300))

    def test_stale_border(self):
        damaged = self.image.copy()
        damaged.paste("white", (10, 10, 11, 100))
        with self.assertRaisesRegex(ValueError, "desktop.*'changed': 90"):
            self.scene.exact("desktop", self.image, damaged, (0, 0, 400, 400),
                             [(100, 100, 300, 300)])

    def test_empty(self):
        for box in [(0, 0, 0, 10), (0, 0, 5, 5)]:
            with self.assertRaisesRegex(ValueError, "empty"):
                difference(self.image, self.image, box, [(0, 0, 10, 10)])

    def test_geometry(self):
        with self.assertRaisesRegex(ValueError, "stale geometry"):
            difference(self.image, self.image.crop((0, 0, 399, 400)), (0, 0, 10, 10))

    def test_cursor_cannot_animate(self):
        before = faces(self.image, (0, 0))
        self.image.paste(RED, (64, 64, 96, 96))
        self.image.paste(CYAN, (250, 250, 282, 282))
        self.assertFalse(transition(before, faces(self.image, (0, 0))))

    def test_insufficient_exposure(self):
        other = self.image.copy()
        other.paste(RED, (60, 60, 240, 240))
        for cover in [(0, 0, 235, 345), (0, 0, 322, 345)]:
            self.assertFalse(transition(faces(self.image, (0, 0), cover),
                                        faces(other, (0, 0), cover)))
        self.assertTrue(transition(faces(self.image, (0, 0)), faces(other, (0, 0))))


if __name__ == "__main__":
    unittest.main()
