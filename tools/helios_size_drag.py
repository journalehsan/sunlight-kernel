"""Measure the libwayland fixture's visible client area during a native corner drag."""
from pathlib import Path
import time
from PIL import Image, ImageChops


def exercise(request, output):
    def capture(name):
        path = (output / (name + ".ppm")).resolve()
        request("screendump", filename=str(path))
        return Image.open(path).convert("RGB")

    def bounds(screen):
        return ImageChops.difference(screen, Image.new("RGB", screen.size, (218, 23, 172))).convert(
            "L").point(lambda value: 255 if value == 0 else 0).getbbox()

    def hmp(command):
        request("human-monitor-command", **{"command-line": command})

    templates = []
    for name, hx, hy in (("pointer", 3, 2), ("resize-nwse", 16, 16),
                         ("resize-nesw", 16, 16), ("resize-h", 16, 16), ("resize-v", 16, 16)):
        sprite = Image.open(Path(__file__).resolve().parents[1] / "assets/cursors" / (name + ".tga")).convert("RGBA")
        points = [(x, y, rgb[:3]) for y in range(sprite.height) for x in range(sprite.width)
                  if (rgb := sprite.getpixel((x, y)))[3] == 255]
        templates.append((hx, hy, points))

    def pointer(screen):
        raw = screen.tobytes()
        for hx, hy, points in templates:
            ax, ay, color = next((p for p in points if 0 < min(p[2]) < 255), points[0])
            start = 0
            while (offset := raw.find(bytes(color), start)) >= 0:
                start = offset + 1
                if offset % 3:
                    continue
                left = offset // 3 % screen.width - ax
                top = offset // 3 // screen.width - ay
                if 0 <= left < screen.width - 31 and 0 <= top < screen.height - 31 and all(
                    screen.getpixel((left + x, top + y)) == rgb for x, y, rgb in points
                ):
                    return left + hx, top + hy
        raise RuntimeError("native cursor not located")

    for attempt in range(40):
        rect = bounds(capture("drag-start"))
        if rect and rect[2] - rect[0] == 256 and rect[3] - rect[1] == 160:
            break
        time.sleep(.2)
    else:
        raise RuntimeError(f"initial fixture geometry: {rect}")
    left, top, right, bottom = rect
    for attempt in range(100):
        x, y = pointer(capture("drag-pointer"))
        dx, dy = right - 1 - x, bottom - 1 - y
        if max(abs(dx), abs(dy)) <= 2:
            break
        def motion(delta):
            return min(16, max(-16, int(delta / 1.5))) or (1 if delta > 0 else -1 if delta < 0 else 0)
        hmp(f"mouse_move {motion(dx)} {-motion(dy)}")
        time.sleep(.09)
    else:
        raise RuntimeError("cursor did not reach fixture corner")
    hmp("mouse_button 1")
    time.sleep(.8)
    try:
        for name, step, expected in (("minimum", -20, (220, 120)), ("maximum", 20, (256, 160))):
            for _ in range(8 if step < 0 else 16):
                hmp(f"mouse_move {step} {-step}")
                time.sleep(.1)
            time.sleep(.4)
            actual = bounds(capture("drag-" + name))
            assert actual == (left, top, left + expected[0], top + expected[1]), (name, actual)
    finally:
        hmp("mouse_button 0")
    (output / "drag-pass.txt").write_text("256x160 -> 220x120 -> 256x160\n")
