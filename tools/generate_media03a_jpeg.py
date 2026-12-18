#!/usr/bin/env python3
"""Generate the MEDIA-03A JPEG corpus and record reproducible provenance."""

import hashlib
import json
import subprocess
import tempfile
from pathlib import Path

from PIL import Image, ImageOps

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "sunlight-media/tests/fixtures/jpeg"


def run(*command):
    return subprocess.check_output(command)


def make(name, size, pixel, *, subsampling=0, mode="RGB"):
    image = Image.new(mode, size)
    image.putdata([pixel(x, y) for y in range(size[1]) for x in range(size[0])])
    image.save(FIXTURES / name, quality=90, subsampling=subsampling)


def main():
    FIXTURES.mkdir(parents=True, exist_ok=True)
    make("SOLID.JPG", (16, 16), lambda x, y: (214, 35, 72))
    make("CHECK.JPG", (64, 64), lambda x, y:
         ((220, 222, 225) if (x // 8 + y // 8) % 2 else (28, 30, 33)),
         subsampling=1)
    make("GRAY.JPG", (31, 17), lambda x, y: (3 * x + 9 * y) % 256, mode="L")
    bars = [(220, 32, 36), (30, 212, 62), (32, 50, 226), (228, 189, 37)]
    make("ODD.JPG", (37, 19), lambda x, y: bars[x // 10], subsampling=2)
    make("BARS.JPG", (320, 240), lambda x, y:
         tuple(value * (240 - y // 2) // 240 for value in bars[x // 80]),
         subsampling=2)
    photo = ROOT / "docs/images/Levobo-Thinkpad-SunligtOS-Devices.jpeg"
    ImageOps.fit(Image.open(photo).convert("RGB"), (640, 360)).save(
        FIXTURES / "PHOTO.JPG", quality=90, subsampling=2)
    with tempfile.TemporaryDirectory() as tmp:
        avi = Path(tmp) / "BARS.AVI"
        run("ffmpeg", "-v", "error", "-threads", "1", "-i", FIXTURES / "BARS.JPG",
            "-frames:v", "1", "-c:v", "mjpeg", "-threads", "1", "-pix_fmt", "yuvj420p",
            "-huffman", "default", "-q:v", "3", avi)
        run("ffmpeg", "-v", "error", "-i", avi, "-map", "0:v:0", "-frames:v", "1",
            "-c:v", "copy", "-f", "image2", "-update", "1", "-y", FIXTURES / "AVI.JPG")
        avi_hash = hashlib.sha256(avi.read_bytes()).hexdigest()
        assert "MJPG" in run("ffprobe", "-v", "error", "-show_streams", avi).decode()
    origin = {
        "SOLID.JPG": ("generated solid RGB", "4:4:4"),
        "CHECK.JPG": ("generated asymmetric-color checkerboard", "4:2:2"),
        "GRAY.JPG": ("generated odd-size grayscale ramp", "grayscale"),
        "ODD.JPG": ("generated odd-size color bars", "4:2:0"),
        "BARS.JPG": ("generated vertical color bars with top-to-bottom gradient", "4:2:0"),
        "PHOTO.JPG": (str(photo.relative_to(ROOT)), "4:2:0"),
        "AVI.JPG": ("encoded MJPG AVI video from BARS.JPG; stream copied packet 0", "4:2:0"),
    }
    records = {}
    for name, (provenance, subsampling) in origin.items():
        path = FIXTURES / name
        with Image.open(path) as image:
            records[name] = dict(dimensions=image.size, mode="SOF0 baseline",
                                 subsampling=subsampling, bytes=path.stat().st_size,
                                 sha256=hashlib.sha256(path.read_bytes()).hexdigest(),
                                 provenance=provenance)
    (FIXTURES / "manifest.json").write_text(json.dumps({
        "pillow": Image.__version__, "jpeg": Image.core.jpeglib_version,
        "ffmpeg": run("ffmpeg", "-version").decode().splitlines()[0],
        "source_photo_sha256": hashlib.sha256(photo.read_bytes()).hexdigest(),
        "source_avi_sha256": avi_hash, "fixtures": records,
    }, indent=2) + "\n")


if __name__ == "__main__":
    main()
