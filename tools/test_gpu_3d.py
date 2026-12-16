"""Diskless native desktop qualification for QEMU virtio-vga and virtio-vga-gl."""
import argparse
from pathlib import Path
import time

from desktop_tty_ux_gate import Guest


def run(iso, out, node, firmware):
    guest = Guest(iso, out, offline=True, gpu_trace=True, rendernode=node,
                  optical_firmware=firmware, q35_dvd=firmware is None)
    try:
        guest.wait("[TTY]  Login screen ready")
        time.sleep(3)
        guest.key("ret")
        guest.type("root\n")
        guest.wait("[SESSION] switched to F2 GraphicalDesktop")
        guest.wait("[DISPLAY] gpu_set_scanout OK")
        time.sleep(3)
        guest.request("human-monitor-command", {"command-line": "mouse_move 25 15"})
        time.sleep(1)
        if node:
            info = Path(f"/proc/{guest.process.pid}/fdinfo")
            with (out / "drm.txt").open("w") as log:
                for entry in info.iterdir():
                    try:
                        data = entry.read_text()
                    except FileNotFoundError:
                        continue
                    if "drm-driver" in data:
                        log.write(data)
        else:
            guest.request("screendump", {"filename": str(guest.out / "desktop.ppm")})
        guest.switch("f1")
        time.sleep(1)
        guest.type("root")
        guest.key("tab")
        guest.key("spc")
        guest.key("ret")
        guest.wait("[TTY]  Built-in shell ready")
        guest.type("shutdown\n")
        guest.wait("[ACPI] Writing S5", timeout=20)
        for _ in range(100):
            if guest.request("query-status")["status"] == "shutdown":
                break
            time.sleep(.1)
        else:
            raise RuntimeError("guest did not shut down")
    finally:
        guest.close()
    serial = guest.read()
    trace = (out / "gpu.trace").read_text()
    assert "cursor_mode=software" in serial
    assert "virtio_gpu_cmd_res_xfer_toh_2d res 0x1" in trace
    assert "virtio_gpu_cmd_res_flush res 0x1" in trace
    if not node:
        assert "[GPU3D] virgl=false capsets=0" in serial
        assert "virtio_gpu_cmd_ctx_create" not in trace
        return
    assert "[GPU3D] virgl=true capsets=2" in serial
    assert "index=0 id=1 version=1 bytes=308" in serial
    assert "index=1 id=2 version=2 bytes=1408" in serial
    assert trace.count("virtio_gpu_cmd_ctx_create") == 2
    assert trace.count("virtio_gpu_cmd_ctx_destroy") == 2
    assert "draw=false hash=b5cfd1c5 corner=ffff0000 inside=ffff0000 released" in serial
    assert "draw=true hash=b4ff81c5 corner=ffff0000 inside=ff00ff00 released" in serial
    pos = 0
    for _ in range(2):
        for event in ("cmd_ctx_create", "cmd_res_create_3d res 0x4",
                      "cmd_res_back_attach res 0x4", "cmd_ctx_res_attach",
                      "cmd_ctx_submit", "cmd_res_xfer_fromh_3d", "fence_resp",
                      "cmd_ctx_res_detach", "cmd_res_back_detach res 0x4",
                      "cmd_res_unref res 0x4", "cmd_ctx_destroy"):
            pos = trace.index("virtio_gpu_" + event, pos) + 1


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("--rendernode", default="/dev/dri/renderD128")
    parser.add_argument("--out", type=Path, default=Path("target/gpu-3d"))
    parser.add_argument("--ovmf", action="store_true", help="use OVMF on Q35 with DVD boot order")
    args = parser.parse_args()
    firmware = None if args.ovmf else False
    run(args.iso, args.out / "ordinary", None, firmware)
    run(args.iso, args.out / "virgl", args.rendernode, firmware)
    print("PASS ordinary and VirGL desktop, readback, cleanup and guest S5")
