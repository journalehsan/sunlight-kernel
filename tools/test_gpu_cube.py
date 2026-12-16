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
                return self.locate_pointer(image)
            except RuntimeError:
                time.sleep(.08)
        image.save(self.out / "pointer-failure.png")
        raise RuntimeError("Could not locate cursor during animation")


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

    def pixels(name):
        image = Image.open(out / (name + ".png"))
        return {rgb: n for n, rgb in image.crop((481, 264, 801, 584)).getcolors(102400)}

    # At the first angle the +Z side covers the later -Z triangles.
    # After the quarter turn -Z is exposed. +Y remains on top throughout.
    cyan, red, top = (40, 191, 255), (255, 72, 96), (171, 104, 255)
    for name in ("open1", "open2"):
        colors = pixels(name)
        assert colors.get(cyan, 0) > 4000 and colors.get(red, 0) == 0
        assert colors.get(top, 0) > 4000
    colors = pixels("motion")
    assert colors.get(red, 0) > 4000 and colors.get(cyan, 0) == 0
    assert colors.get(top, 0) > 4000
    for name in ("closed1", "closed2"):
        assert pixels(name).get((10, 18, 36), 0) < 1000
    assert Guest.locate_pointer(Image.open(out / "open1.png")) != Guest.locate_pointer(
        Image.open(out / "motion.png"))
    samples = json.loads((out / "samples.json").read_text())
    for (a, cpu_a, engines_a), (b, cpu_b, engines_b) in zip(samples, samples[1:]):
        assert engines_a.keys() == engines_b.keys()
        render = sum(engines_b.values()) - sum(engines_a.values())
        print(f"{b-a:.3f}s QEMU CPU {100*(cpu_b-cpu_a)/(b-a):.2f}% "
              f"render {render} ns ({render/1e7/(b-a):.3f}%)")


def run(iso, out, ovmf):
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
        time.sleep(3)
        samples = [sample(g)]
        time.sleep(2)
        samples.append(sample(g))
        for launch in (1, 2):
            g.key("ctrl", "alt", "g")
            g.wait("[CUBE] open", launch, 6)
            time.sleep(.65)
            capture(out, f"open{launch}")
            if launch == 1:
                g.request("human-monitor-command", {"command-line": "mouse_move 90 45"})
                time.sleep(1.6)
                capture(out, "motion")
                time.sleep(3)
                samples.append(sample(g))
                (out / "samples.json").write_text(json.dumps(samples))
            if launch == 1:
                g.key("ctrl", "alt", "g")
            else:
                g.click(788, 252)
            g.wait("[CUBE] closed", launch, 5)
            time.sleep(.4)
            capture(out, f"closed{launch}")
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


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--ovmf", action="store_true")
    args = parser.parse_args()
    run(args.iso, args.out, args.ovmf)
