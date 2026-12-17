"""Diskless native VirGL cube qualification. Requires KVM, i915 and Pillow."""
import argparse
import json
import os
from pathlib import Path
import re
import socket
import struct
import time

from PIL import Image
from desktop_tty_ux_gate import Guest


def capture(out, name):
    """EGL headless has no QMP surface. Request a full raw RFB update."""
    with socket.socket(socket.AF_UNIX) as sock:
        sock.settimeout(8)
        sock.connect(str(out / "vnc.sock"))
        with sock.makefile("rb") as stream:
            def read(fmt):
                return struct.unpack(">" + fmt, stream.read(struct.calcsize(">" + fmt)))

            sock.sendall(stream.read(12))
            assert 1 in stream.read(read("B")[0])
            sock.sendall(b"\1")
            assert read("I") == (0,)
            sock.sendall(b"\1")
            w, h, n = read("HH16xI")
            stream.read(n)
            sock.sendall(struct.pack(">B3xBBBBHHHBBB3x", 0, 32, 24, 0, 1, 255, 255, 255, 16, 8, 0))
            sock.sendall(struct.pack(">BBHi", 2, 0, 1, 0))
            sock.sendall(struct.pack(">BBHHHH", 3, 0, 0, 0, w, h))
            typ, num = read("BxH")
            assert typ == 0
            image = Image.new("RGB", (w, h))
            for _ in range(num):
                x, y, rw, rh, enc = read("HHHHi")
                assert enc == 0
                rect = Image.frombytes("RGB", (rw, rh), stream.read(rw*rh*4), "raw", "BGRX")
                image.paste(rect, (x, y))
            if name:
                image.save(out / (name + ".png"))
            return image


class CubeGuest(Guest):
    def pointer(self):
        # A screen update can straddle cursor damage while animating.
        for _ in range(5):
            image = capture(self.out, None)
            try:
                point = self.locate_pointer(image)
            except RuntimeError:
                time.sleep(.08)
                continue
            with (self.out / "pointer.jsonl").open("a") as log:
                print(json.dumps(point), file=log)
            if all(abs(actual - goal) <= 3 for actual, goal in zip(point, self.close_target)):
                image.save(self.out / "hover.png")
            return point
        image.save(self.out / "pointer-failure.png")
        raise RuntimeError("Could not locate cursor during animation")


def face_counts(image, size):
    if image.size != size or size[0] < 322 or size[1] < 368:
        raise ValueError(f"RFB {image.size} incompatible with Display {size}")
    left, top = (size[0] - 320) // 2 + 1, (size[1] - 320) // 2 + 24
    colors = {rgb: count for count, rgb in
              image.crop((left, top, left + 320, top + 320)).getcolors(102400)}
    return [colors.get(color, 0) for color in
            ((40, 191, 255), (255, 72, 96), (171, 104, 255), (10, 18, 36))]


def matches(counts, stage):
    cyan, red, top, background = counts
    if stage.startswith("closed"):
        return background < 1000 and max(cyan, red, top) < 1000
    if stage.startswith("motion"):
        return red > 4000 and cyan == 0 and top > 4000
    return cyan > 4000 and red == 0 and top > 4000


def observe(out, stage, size):
    deadline = time.monotonic() + 6.4
    while True:
        image = capture(out, None)
        counts = face_counts(image, size)
        try:
            point = Guest.locate_pointer(image)
        except RuntimeError:
            point = None
        with (out / "observations.jsonl").open("a") as log:
            print(json.dumps(dict(stage=stage, size=image.size, counts=counts,
                                  pointer=point, time=time.monotonic())), file=log)
        if point and matches(counts, stage):
            image.save(out / f"{stage}.png")
            return point
        if time.monotonic() >= deadline:
            image.save(out / f"{stage}-failure.png")
            raise RuntimeError(f"{stage}: size={size}, counts={counts}, pointer={point}")
        time.sleep(.08)


def sample(guest):
    proc = Path(f"/proc/{guest.process.pid}")
    ticks = sum(map(int, (proc / "stat").read_text().split()[13:15]))
    engines = {}
    for entry in (proc / "fdinfo").iterdir():
        try:
            data = entry.read_text()
        except FileNotFoundError:
            continue
        if "drm-engine-render:" in data:
            client = re.search(r"drm-client-id:\s+(\d+)", data)[1]
            engines[client] = int(re.search(r"drm-engine-render:\s+(\d+)", data)[1])
    assert engines
    return (time.monotonic(), ticks / os.sysconf("SC_CLK_TCK"), engines)


def verify(out):
    serial = (out / "serial.log").read_text()
    trace = (out / "gpu.trace").read_text()
    assert "cursor_mode=software" in serial and "[ACPI] Writing S5" in serial
    assert "frame failed" not in serial and "SHM release failed" not in serial
    assert "hash=b5cfd1c5" in serial and "hash=b4ff81c5" in serial
    reports = re.findall(r"closed id=(\d+) elapsed_ms=(\d+) rendered=(\d+) draw_ms=(\d+) presented=(\d+)", serial)
    assert len(reports) == 2 and reports[0][0] != reports[1][0]
    total = 0
    for report in reports:
        win, ms, frames, drawing, presented = map(int, report)
        assert frames == presented and frames >= 10 and drawing > 0
        total += frames
        print(f"window {win}: {frames} frames in {ms} ms, draw calls {drawing} ms, "
              f"{frames*1000/ms:.2f} rendered/s, {presented*1000/ms:.2f} presented/s")
    blocks = trace.split("virtio_gpu_cmd_ctx_create ctx 0x1, name cube")[1:]
    assert len(blocks) == total
    assert trace.count("cmd_ctx_destroy") == trace.count("cmd_ctx_create") == total + 2
    for block in blocks:
        pos = 0
        for event in ("cmd_res_create_3d res 0x4, fmt 0x1, w 320, h 320",
                      "cmd_res_back_attach res 0x4", "cmd_res_create_3d res 0x5, fmt 0x12",
                      "cmd_res_create_3d res 0x6", "cmd_res_create_3d res 0x7",
                      "cmd_ctx_submit", "cmd_res_xfer_fromh_3d", "fence_resp",
                      "cmd_res_unref res 0x7", "cmd_res_unref res 0x6", "cmd_res_unref res 0x5",
                      "cmd_res_back_detach res 0x4", "cmd_res_unref res 0x4", "cmd_ctx_destroy",
                      "cmd_res_xfer_toh_2d res 0x1", "cmd_res_flush res 0x1"):
            pos = block.index(event, pos) + 1
        assert block.count("cmd_ctx_res_attach") == block.count("cmd_ctx_res_detach") == 4

    samples = json.loads((out / "samples.json").read_text())
    for (a, cpu_a, engines_a), (b, cpu_b, engines_b) in zip(samples, samples[1:]):
        assert engines_a.keys() == engines_b.keys()
        render = sum(engines_b.values()) - sum(engines_a.values())
        print(f"{b-a:.3f}s QEMU CPU {100*(cpu_b-cpu_a)/(b-a):.2f}% "
              f"render {render} ns ({render/1e7/(b-a):.3f}%)")


def sustain(guest, out, size):
    deadline = time.monotonic() + 240
    checkpoint = 400
    proc = Path(f"/proc/{guest.process.pid}")
    with (out / "sustained.jsonl").open("x") as log:
        while time.monotonic() < deadline:
            serial = guest.read()
            if "[CUBE] closed" in serial or "frame failed" in serial:
                raise RuntimeError("unexpected cube termination")
            if serial.count("[GPU-COMP] registered ready") != 2:
                raise RuntimeError("unexpected compositor registration count")
            trace = (out / "gpu.trace").read_bytes()
            contexts = trace.count(b"cmd_ctx_create ctx 0x1, name cube")
            if contexts >= checkpoint:
                started = time.monotonic()
                guest.move(410 if checkpoint % 800 else 430, 200)
                observe(out, f"open-at-{checkpoint}", size)
                observe(out, f"motion-at-{checkpoint}", size)
                stamp, cpu, engines = sample(guest)
                print(json.dumps(dict(checkpoint=checkpoint, contexts=contexts,
                                      time=stamp, check_seconds=stamp-started,
                                      cpu=cpu, engines=engines, load=os.getloadavg(),
                                      rss_pages=int((proc / "statm").read_text().split()[1]),
                                      pressure=Path("/proc/pressure/cpu").read_text())),
                      file=log, flush=True)
                if checkpoint == 2000:
                    if stamp > deadline:
                        break
                    return
                checkpoint += 400
            time.sleep(.5)
    raise TimeoutError("240 s sustained observation budget")


def run(iso, out, ovmf, sustained=False):
    out.mkdir(parents=True, exist_ok=False)
    g = CubeGuest(iso, out, offline=True, gpu_trace=True, rendernode="/dev/dri/renderD128",
              optical_firmware=None if ovmf else False, q35_dvd=ovmf, vnc_capture=True)
    try:
        g.wait("[TTY]  Login screen ready", timeout=180)
        time.sleep(3)
        g.key("ret")
        g.type("root\n")
        g.wait("[SESSION] switched to F2 GraphicalDesktop")
        g.wait("[DISPLAY] gpu_set_scanout OK")
        g.wait("[GPU-COMP] registered ready")
        g.wait("[DISPLAY] cursor_mode=software")
        g.wait("[VORTEX] wallpaper decode ok")
        size = tuple(map(int, re.search(r"\[DISPLAY\] compositor size (\d+)x(\d+)", g.read()).groups()))
        g.close_target = ((size[0] - 320) // 2 + 308, (size[1] - 320) // 2 + 12)
        observe(out, "closed0", size)
        samples = [sample(g)]
        time.sleep(2)
        samples.append(sample(g))
        for launch in (1, 2):
            g.key("ctrl", "alt", "g")
            g.wait("[CUBE] open", launch, 6)
            initial = observe(out, f"open{launch}", size)
            if launch == 1:
                g.request("human-monitor-command", {"command-line": "mouse_move 90 45"})
                assert observe(out, "motion", size) != initial
                if sustained:
                    sustain(g, out, size)
                time.sleep(3)
                samples.append(sample(g))
                (out / "samples.json").write_text(json.dumps(samples))
            if launch == 1:
                g.key("ctrl", "alt", "g")
            else:
                observe(out, "motion2", size)
                g.click(*g.close_target)
            g.wait("[CUBE] closed", launch, 5)
            observe(out, f"closed{launch}", size)
        g.switch("f1")
        time.sleep(1)
        g.type("root")
        g.key("tab")
        g.key("spc")
        g.key("ret")
        g.wait("[TTY]  Built-in shell ready")
        g.type("shutdown\n")
        g.wait("[ACPI] Writing S5", timeout=20)
        for _ in range(100):
            if g.request("query-status")["status"] == "shutdown":
                break
            time.sleep(.1)
        else:
            raise RuntimeError("guest did not shut down")
    finally:
        g.close()
    verify(out)
    if sustained:
        serial = (out / "serial.log").read_text()
        assert int(re.search(r"presented=(\d+)", serial)[1]) >= 2000
        assert serial.count("[GPU-COMP] registered ready") == 2
        assert "[CUBE] cleanup" not in serial
        assert "[GPU-COMP] reply failed" not in serial and "[GPU-COMP] draw failed" not in serial


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--ovmf", action="store_true")
    parser.add_argument("--sustained", action="store_true")
    args = parser.parse_args()
    run(args.iso, args.out, args.ovmf, args.sustained)
