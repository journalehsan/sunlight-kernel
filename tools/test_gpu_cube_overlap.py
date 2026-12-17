"""COMP-04B. Diskless GL guest, real Calculator and native title-bar drags."""
import argparse
import json
from pathlib import Path
import re
import sys
import time

from PIL import Image, ImageChops
from test_gpu_cube import CubeGuest, capture, observe

CYAN, RED, TOP, CLEAR = (40, 191, 255), (255, 72, 96), (171, 104, 255), (10, 18, 36)


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def outer(origin, cpu=False):
    left, top = origin
    return left, top, left + (342 if cpu else 322), top + (375 if cpu else 345)


def client(origin, cpu=False):
    left, top, right, bottom = outer(origin, cpu)
    return left + 1, top + 24, right - 1, bottom - 1


def rounded_cutouts(box, gpu):
    left, top, right, bottom = box
    x0, y0, x1, y1 = client(gpu)
    return [(max(x0, x), max(y0, y), min(x1, x+10), min(y1, y+10))
            for x in (left, right-10) for y in (top, bottom-10)
            if x < x1 and x+10 > x0 and y < y1 and y+10 > y0]


def locate(image, cpu=False, target=None):
    """Active compact title highlight, including its five-pixel border lead-in."""
    raw = image.tobytes()
    prefix = bytes((72, 72, 80)) * 5 + bytes((94, 94, 102)) * 60
    offset = raw.find(prefix, max(0, target[1]-6)*image.width*3 if target else 0)
    while offset >= 0 and target and abs(offset//3 % image.width - 5 - target[0]) > 6:
        offset = raw.find(prefix, offset+1)
    require(offset >= 0 and offset % 3 == 0, "missing active title")
    origin = offset // 3 % image.width - 5, offset // 3 // image.width
    left, top, right, bottom = outer(origin, cpu)
    for column in [left, right - 1]:
        if column < image.width:
            require(image.getpixel((column, top + 40)) == (72, 72, 80), "side border")
    if bottom <= image.height:
        require(image.getpixel((left + 80, bottom - 1)) == (72, 72, 80), "bottom border")
    return origin


def difference(reference, actual, box, exclusions=()):
    require(reference.size == actual.size, "stale geometry")
    left, top, right, bottom = box
    require(0 <= left < right <= actual.width and 0 <= top < bottom <= actual.height,
            "empty or invalid comparison")
    delta = ImageChops.difference(reference.crop(box), actual.crop(box))
    mask = Image.new("L", delta.size, 255)
    for x0, y0, x1, y1 in exclusions:
        mask.paste(0, (x0-left, y0-top, x1-left, y1-top))
    pixels = mask.histogram()[255]
    require(pixels, "empty comparison mask")
    delta.paste(0, mask=ImageChops.invert(mask))
    channels = delta.split()
    changed = ImageChops.lighter(ImageChops.lighter(*channels[:2]), channels[2])
    return dict(box=box, excluded=exclusions, pixels=pixels,
                changed=changed.width * changed.height - changed.histogram()[0],
                bounds=delta.getbbox())


def faces(image, gpu, cover=None):
    left, top, right, bottom = client(gpu)
    right, bottom = min(image.width, right), min(image.height, bottom)
    require(right > left and bottom > top, "empty GPU crop")
    crop = image.crop((left, top, right, bottom))
    if cover:
        x0, y0, x1, y1 = cover
        crop.paste(0, (x0-left, y0-top, x1-left, y1-top))
    colors = dict((color, count) for count, color in crop.getcolors(320*320))
    return [colors.get(color, 0) for color in (CYAN, RED, TOP, CLEAR)]


def transition(first, current):
    return (first[3] > 2000 and current[3] > 2000
            and max(abs(first[index]-current[index]) for index in range(3)) > 2500
            and max(first[:3] + current[:3]) > 4000)


class Scene(CubeGuest):
    def record(self, stage, **values):
        with (self.out / "checks.jsonl").open("a") as log:
            print(json.dumps(dict(stage=stage, time=time.monotonic(), **values)), file=log)

    def screen(self):
        self.last = capture(self.out, None)
        require(self.last.size == self.size, "stale geometry")
        return self.last

    def frames(self):
        return (self.out / "gpu.trace").read_bytes().count(b"virtio_gpu_fence_resp")

    def move(self, x, y):
        previous = None
        sent = 0
        for _ in range(180):
            current = self.pointer()
            if max(abs(x-current[0]), abs(y-current[1])) <= 3:
                return current
            if current == previous and time.monotonic()-sent < .2:
                time.sleep(.03)
                continue
            events = []
            for axis, delta in zip("xy", (x-current[0], y-current[1])):
                if delta:
                    amount = max(-16, min(16, int(delta/1.5))) or (1 if delta > 0 else -1)
                    events.append(dict(type="rel", data=dict(axis=axis, value=amount)))
            self.request("input-send-event", {"events": events})
            previous, sent = current, time.monotonic()
            time.sleep(.065)
        raise RuntimeError(f"pointer failed to reach {x},{y}")

    def active(self, target, cpu=False):
        deadline = time.monotonic() + 6.4
        while True:
            try:
                origin = locate(self.screen(), cpu, target)
                if target:
                    require(max(abs(a-b) for a, b in zip(origin, target)) <= 6,
                            f"expected {target}, observed {origin}")
                self.record("geometry", target=target, cpu=cpu, outer=outer(origin, cpu),
                            client=client(origin, cpu))
                return origin
            except ValueError:
                if time.monotonic() >= deadline:
                    raise
                time.sleep(.08)

    def drag(self, origin, target, cpu=False):
        start = self.move(origin[0]+130, origin[1]+12)
        before = self.frames()
        self.request("human-monitor-command", {"command-line": "mouse_button 1"})
        time.sleep(.8)
        self.move(start[0]+target[0]-origin[0], start[1]+target[1]-origin[1])
        self.request("human-monitor-command", {"command-line": "mouse_button 0"})
        time.sleep(.8)
        actual = self.active((max(0, target[0]), max(50, target[1])), cpu)
        self.record("drag", start=origin, end=actual, requested=target,
                    fences=self.frames()-before)
        return actual

    def exact(self, stage, reference, image, box, exclusions=()):
        result = difference(reference, image, box, exclusions)
        self.record(stage, **result)
        require(not result["changed"], f"{stage}: {result}")

    def background(self, stage, image, gpu=None, cpu=None):
        excluded = [outer(origin, software) for origin, software in [(gpu, False), (cpu, True)]
                    if origin is not None]
        for x, y in (self.home, self.locate_pointer(image)):
            excluded.append((x-16, y-16, x+30, y+30))
        self.exact(stage+"-desktop", self.desktop, image,
                   (0, 50, self.size[0], self.size[1]-64), excluded)

    def watch(self, stage, gpu, cpu=None, above=False, hidden=False):
        print(stage, gpu, cpu, flush=True)
        first = self.screen()
        pointer = self.locate_pointer(first)
        if not hidden:
            left, top, right, bottom = client(gpu)
            crop = first.crop((left+8, top+22, min(first.width, right-8),
                               min(first.height, bottom-8)))
            exclusions = [(pointer[0]-16, pointer[1]-16, pointer[0]+30, pointer[1]+30)]
            if cpu and not above:
                exclusions.append(outer(cpu, True))
            for x0, y0, x1, y1 in exclusions:
                crop.paste(CLEAR, (x0-left-8, y0-top-22, x1-left-8, y1-top-22))
            palette = {CLEAR, CYAN, RED, TOP, (57, 222, 112), (255, 92, 176)}
            unexpected = [(count, color) for count, color in crop.getcolors(320*320)
                          if color not in palette]
            require(not unexpected, f"{stage}: foreign pixels {unexpected[:5]}")
        self.background(stage, first, gpu, cpu)
        first.save(self.out / f"{stage}.png")
        cover = outer(cpu, True) if cpu and not above else None
        if hidden:
            left, top, right, bottom = client(cpu, True)
            x0, y0, x1, y1 = client(gpu)
            require(left <= x0 and top <= y0 and right >= x1 and bottom >= y1, "partial cover")
        start = self.frames()
        deadline = time.monotonic() + 6.4
        initial = faces(first, gpu, cover)
        samples = 0
        while True:
            image = self.screen()
            require(self.locate_pointer(image) == pointer, "pointer changed")
            if cpu:
                box = outer(cpu, True)
                exclusions = [outer(gpu)] if above else rounded_cutouts(box, gpu)
                self.exact(stage+"-protected", first, image, box, exclusions)
            if not hidden:
                left, top, right, _ = outer(gpu)
                if not cover or cover[1] >= top+24 or cover[3] <= top:
                    self.exact(stage+"-chrome", first, image, (left, top, min(right, image.width), top+24))
            counts = faces(image, gpu, cover)
            elapsed = self.frames()-start
            samples += 1
            self.record(stage, pointer=pointer, initial=initial, counts=counts, fences=elapsed)
            if samples >= 3 and elapsed >= 12 and (hidden or transition(initial, counts)):
                image.save(self.out / f"{stage}-later.png")
                return first
            require(time.monotonic() < deadline, f"{stage}: insufficient animation or fences")
            time.sleep(.08)

    def calculator(self, index):
        self.open_search("calculator")
        self.key("ret")
        self.wait("Calculator phase=window_visible_on_screen", index, 45)
        return self.active(None, True)

    def cube(self, index):
        self.key("ctrl", "alt", "g")
        self.wait("[CUBE] open", index, 6)
        observe(self.out, f"open{index}", self.size)
        observe(self.out, f"motion{index}", self.size)
        return self.active(self.center)

    def close_cube(self, index):
        self.key("ctrl", "alt", "g")
        self.wait("[CUBE] closed", index, 5)

    def restored(self, index):
        observe(self.out, f"closed{index}", self.size)
        self.background(f"closed{index}", self.screen())

    def passed(self, stage):
        self.results[stage] = "PASS"
        print(stage, "PASS", flush=True)

    def exercise(self):
        self.wait("[TTY]  Login screen ready", timeout=180)
        time.sleep(3)
        self.key("ret")
        self.type("root\n")
        for marker in ["[SESSION] switched to F2 GraphicalDesktop", "[DISPLAY] gpu_set_scanout OK",
                       "[GPU-COMP] registered ready", "[DISPLAY] cursor_mode=software",
                       "[VORTEX] wallpaper decode ok"]:
            self.wait(marker)
        self.size = tuple(map(int, re.search(r"compositor size (\d+)x(\d+)", self.read()).groups()))
        width, height = self.size
        self.center = ((width-320)//2, (height-320)//2)
        self.close_target = (self.center[0]+308, self.center[1]+12)
        observe(self.out, "closed0", self.size)
        self.home = self.move(410, 200)
        self.desktop = self.screen()
        require(len(self.desktop.getcolors(width*height)) > 1000, "wallpaper missing")
        self.desktop.save(self.out/"desktop.png")
        gpu = self.cube(1)
        self.passed("A")
        cpu = self.calculator(1)
        require(cpu[0] < gpu[0]+200 and gpu[1]+100 < cpu[1]+375 < gpu[1]+300, "initial overlap")
        template = self.watch("cpu-front", gpu, cpu)
        decoration = template.crop(outer(cpu, True))
        reference = template.crop(client(cpu, True))
        self.passed("B")
        self.click(540, 520)
        self.active(gpu)
        front = self.watch("gpu-front", gpu, cpu, True)
        overlap = (cpu[0]+10, gpu[1]+40, gpu[0]+300, cpu[1]+340)
        require(difference(template, front, overlap)["changed"] > 30000, "missing raise")
        self.click(cpu[0]+140, cpu[1]+12)
        self.active(cpu, True)
        again = self.watch("cpu-again", gpu, cpu)
        self.exact("raised-back", template, again, client(cpu, True),
                   [(cpu[0]+120, cpu[1], cpu[0]+175, cpu[1]+45)])
        self.passed("C")
        for stage, target in [("left", (248, 180)), ("right", (686, 194)),
                              ("full", (470, 225)), ("below", (505, 415))]:
            cpu = self.drag(cpu, target, True)
            scene = self.watch(stage, gpu, cpu, hidden=stage == "full")
            self.exact(stage+"-client", reference, scene.crop(client(cpu, True)),
                       (8, 20, 332, 342))
        self.passed("E")
        for name, point in [("content", (638, 380)), ("boundary", (615, cpu[1]-4)),
                            ("title", (620, cpu[1]+12)), ("software", (610, cpu[1]+74)),
                            ("border", (cpu[0], cpu[1]+60)), ("cpu-close", (cpu[0]+328, cpu[1]+12)),
                            ("gpu-close", self.close_target), ("exposed", (510, 325))]:
            self.move(*point)
            frame = self.screen()
            actual = self.locate_pointer(frame)
            self.record(name, pointer=actual, target=point)
            frame.save(self.out / f"cursor-{name}.png")
        self.move(563, 300)
        restored = self.watch("after-hover", gpu, cpu)
        self.exact("cursor-restored", reference, restored.crop(client(cpu, True)),
                   (8, 0, 332, 342))
        self.exact("title-restored", decoration,
                   restored.crop(outer(cpu, True)), (8, 0, 334, 24))
        self.passed("G")
        for name, target in [("left-edge", (-24, 210)), ("top-edge", (350, 24)),
                             ("right-edge", (width-220, 210)), ("corner", (width-220, height-240)),
                             ("bottom-edge", (880, height-240)), ("returned", self.center)]:
            gpu = self.drag(gpu, target)
            self.watch(name, gpu, cpu, True)
        self.passed("D")
        self.passed("F")
        self.click(cpu[0]+328, cpu[1]+12)
        self.active(gpu)
        self.watch("cpu-closed", gpu)
        self.close_cube(1)
        self.restored(1)
        gpu = self.cube(2)
        cpu = self.calculator(2)
        cpu = self.drag(cpu, (526, 81), True)
        before = self.watch("second", gpu, cpu)
        self.close_cube(2)
        self.active(cpu, True)
        after = self.screen()
        after.save(self.out/"cpu-alone.png")
        self.exact("survivor", before, after, client(cpu, True))
        self.background("gpu-closed", after, cpu=cpu)
        self.click(cpu[0]+304, cpu[1]+12)
        self.restored(2)
        gpu = self.cube(3)
        self.watch("reopened", gpu)
        self.click(width//2, height-30)
        self.active(cpu, True)
        self.watch("dock-restored", gpu, cpu)
        self.close_cube(3)
        self.click(cpu[0]+328, cpu[1]+12)
        self.restored(3)
        self.passed("H")
        self.switch("f1")
        time.sleep(1)
        self.type("root")
        for key in ["tab", "spc", "ret"]:
            self.key(key)
        self.wait("[TTY]  Built-in shell ready")
        self.type("shutdown\n")
        self.wait("[ACPI] Writing S5", timeout=20)
        for _ in range(100):
            if self.request("query-status")["status"] == "shutdown":
                return
            time.sleep(.1)
        raise RuntimeError("missing shutdown")


def run(iso, out, ovmf):
    out.mkdir(parents=True, exist_ok=False)
    guest = Scene(iso, out, offline=True, gpu_trace=True, rendernode="/dev/dri/renderD128",
                  optical_firmware=None if ovmf else False, q35_dvd=ovmf, vnc_capture=True)
    guest.results = dict.fromkeys("ABCDEFGH", "NOT_RUN")
    result = dict(argv=sys.argv, scenarios=guest.results, status="FAIL")
    try:
        guest.exercise()
        reports = re.findall(r"closed id=(\d+) elapsed_ms=\d+ rendered=(\d+) draw_ms=(\d+) presented=(\d+)", guest.read())
        require(len(reports) == len(set(row[0] for row in reports)) == 3, "window lifecycle")
        require(all(a == b and int(a) >= 10 and int(ms) > 0 for _, a, ms, b in reports), "draw failure")
        result["frames"] = sum(int(row[1]) for row in reports)
        trace = (out/"gpu.trace").read_text()
        blocks = trace.split("cmd_ctx_create ctx 0x1, name cube")[1:]
        require(len(blocks) == result["frames"], "trace count")
        for block in blocks:
            offset = 0
            for event in ("cmd_res_create_3d res 0x4, fmt 0x1, w 320, h 320", "cmd_ctx_submit",
                          "cmd_res_xfer_fromh_3d", "fence_resp", "cmd_res_back_detach res 0x4",
                          "cmd_res_unref res 0x4", "cmd_ctx_destroy", "cmd_res_xfer_toh_2d res 0x1",
                          "cmd_res_flush res 0x1"):
                offset = block.index(event, offset)+len(event)
        require("frame failed" not in guest.read() and "SHM release failed" not in guest.read(),
                "guest frame or release failure")
        result["status"] = "PASS"
    except Exception as error:
        result["error"] = str(error)
        if hasattr(guest, "last"):
            guest.last.save(out/"failure.png")
        raise
    finally:
        guest.close()
        (out/"result.json").write_text(json.dumps(result, indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--ovmf", action="store_true")
    run(**vars(parser.parse_args()))
