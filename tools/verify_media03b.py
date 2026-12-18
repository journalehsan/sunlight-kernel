"""Verify exported packets against ffprobe and BGRA against libjpeg."""
import hashlib
import json
from pathlib import Path

from PIL import Image, ImageChops

ROOT = Path("target/media03b")


def verify():
    manifest = json.loads((ROOT / "fixtures.json").read_text())
    lines = (ROOT / "host.txt").read_text().splitlines()
    assert lines[-1] == "cycles PASS"
    for name, clip in manifest["clips"].items():
        data = (ROOT / f"{name}.AVI").read_bytes()
        assert hashlib.sha256(data).hexdigest() == clip["sha256"]
        video = next(item for item in clip["streams"] if item["codec_type"] == "video")
        size = video["width"], video["height"]
        count = len(clip["packets"])
        base = video["time_base"].replace("/", " ")
        assert (f"meta {name} {video['index']} {size[0]} {size[1]} {base} {count} "
                f"{str(name == 'PCM').lower()}") in lines
        rows = [line for line in lines if line.startswith(f"frame {name} ")]
        assert len(rows) == count == len(set(row.split()[-1] for row in rows))
        results = []
        for index, (start, length, pts, digest) in enumerate(clip["packets"]):
            assert rows[index].startswith(f"frame {name} {index} {start} {length} {pts} ")
            path = ROOT / f"{name}-{index}"
            compressed = path.with_suffix(".jpg").read_bytes()
            assert compressed == data[start:start + length]
            assert hashlib.sha256(compressed).hexdigest() == digest
            raw = path.with_suffix(".bgra").read_bytes()
            assert len(raw) == size[0] * size[1] * 4 and set(raw[3::4]) == {255}
            actual = Image.frombytes("RGB", size, raw, "raw", "BGRX")
            with Image.open(path.with_suffix(".jpg")) as image:
                diff = ImageChops.difference(actual, image.convert("RGB"))
            hist = diff.histogram()
            bins = [sum(hist[level::256]) for level in range(256)]
            mean = sum(level * amount for level, amount in enumerate(bins)) / sum(bins)
            p95 = next(level for level in range(256) if sum(bins[:level+1])*100 >= 95*sum(bins))
            peak = max(level for level, amount in enumerate(bins) if amount)
            assert mean <= 3 and p95 <= 8 and peak <= 100, (name, index, mean, p95, peak)
            results.append([round(mean, 6), p95, peak, hashlib.sha256(raw).hexdigest()])
        clip["pixels"] = results
        print(name, count, [max(values) for values in list(zip(*results))[:3]])
    (ROOT / "verified.json").write_text(json.dumps(manifest, indent=2) + "\n")


if __name__ == "__main__":
    verify()
