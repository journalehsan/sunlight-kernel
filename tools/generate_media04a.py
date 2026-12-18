"""Use the 03B generator and verify unique MJPEG packets with ffprobe."""
import json
from pathlib import Path
import generate_media03b as fixtures

if __name__ == "__main__":
    fixtures.ROOT = Path("target/media04a")
    fixtures.ROOT.mkdir(parents=True, exist_ok=True)
    clips = dict(WIDE=fixtures.generate("WIDE", "30", 150, (640, 360)),
                 LONG=fixtures.generate("LONG", "24", 1440))
    (fixtures.ROOT / "fixtures.json").write_text(json.dumps(clips, indent=2))
