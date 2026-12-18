"""Match unscaled guest pixels before lossy encoding."""
import hashlib
import json
from pathlib import Path
from PIL import Image
from test_media03b import screen_match

root = Path("target/media04a/visual")
refs = Path("target/media03b")
matches = {}
bounds = None
pixels = {}
for index in range(120):
    image = Image.frombytes("RGB", (320, 240), (refs / f"MAIN-{index}.bgra").read_bytes(),
                            "raw", "BGRX")
    pixels[image.crop((12, 12, 308, 228)).tobytes()] = index
assert len(pixels) == 120
for shot in sorted(root.glob("desktop-*.ppm")):
    if bounds is None:
        for index in range(120):
            try:
                left, top, _, _ = screen_match(shot, refs, index)["frame"]
                bounds = left+12, top+12, left+308, top+228
                break
            except RuntimeError:
                continue
    with Image.open(shot) as screen:
        identity = pixels.get(screen.crop(bounds).tobytes()) if bounds else None
        matches[shot.name] = [identity, hashlib.sha256(shot.read_bytes()).hexdigest()]
        if identity is not None:
            screen.save(shot.with_suffix(".png"))
(root / "matches.json").write_text(json.dumps(matches, indent=2))
observed = [row[0] for row in matches.values() if row[0] is not None]
print(observed)
assert len(set(observed)) >= 3 and observed == sorted(observed)
