"""Exercise one release with isolated disk overlays and ordinary keyboard login."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import time

parser = argparse.ArgumentParser()
for name in ("boot", "state", "aux", "vars", "output"):
    parser.add_argument(name, type=Path)
mode = parser.add_mutually_exclusive_group()
mode.add_argument("--altered", action="store_true")
mode.add_argument("--retirement", action="store_true")
mode.add_argument("--linux-mmap", action="store_true")
mode.add_argument("--qalculate", action="store_true")
mode.add_argument("--session-wayland", action="store_true")
mode.add_argument("--session-lifecycle", action="store_true")
mode.add_argument("--session-roundtrip", action="store_true")
mode.add_argument("--size-drag", action="store_true")
mode.add_argument("--expect-held-description", action="store_true")
mode.add_argument("--pre-login-shutdown", action="store_true",
                  help="expect the diagnostic init to shut down after lifecycle cycles")
parser.add_argument("--accel", choices=("tcg", "kvm"), default="tcg")
parser.add_argument("--smp", type=int, choices=(1, 2, 4), default=1)
parser.add_argument("--cycles", action="store_true")
parser.add_argument("--regions", action="store_true",
                    help="run the Alpine libwayland region fixture before the application")
parser.add_argument("--sizes", action="store_true",
                    help="exercise two XDG roles and four isolated invalid-size clients")
parser.add_argument("--geometry", action="store_true",
                    help="exercise committed XDG geometry with the Alpine libwayland client")
parser.add_argument("--probe-count", type=int, choices=range(9), default=8,
                    help="run only this many retirement regression probes before shutdown")
args = parser.parse_args()
session_test = args.session_wayland or args.session_lifecycle or args.session_roundtrip or args.size_drag
if args.pre_login_shutdown and not args.cycles:
    parser.error("--pre-login-shutdown requires --cycles")
args.output.mkdir(parents=True, exist_ok=False)
serial = args.output / "serial.log"
variables = args.output / "vars.fd"
shutil.copyfile(args.vars, variables)
cmd = ["qemu-system-x86_64", "-accel", args.accel, "-cpu", "host" if args.accel == "kvm" else "max", "-m", "4096",
       "-smp", str(args.smp), "-display", "none", "-monitor", "none", "-qmp", "stdio",
       "-serial", f"file:{serial}", "-no-reboot", "-boot", "order=c", "-drive",
       f"file={args.boot},format=raw,if=ide,snapshot=on,index=0", "-drive",
       "if=pflash,format=raw,readonly=on,file=/usr/share/edk2/x64/OVMF_CODE.4m.fd",
       "-drive", f"if=pflash,format=raw,file={variables}", "-device",
       "virtio-rng-pci,disable-modern=on", "-device", "virtio-vga,xres=1280,yres=800",
       "-nic", "none"]
for address, name in enumerate(("state", "aux"), 10):
    cmd.extend(["-drive", f"file={getattr(args,name)},format=raw,if=none,id={name},snapshot=on",
                "-device", f"virtio-blk-pci,drive={name},disable-modern=on,addr={address:#x}"])
(args.output / "command.json").write_text(json.dumps(cmd, indent=2))
with (args.output / "qemu.log").open("w") as errors, subprocess.Popen(
        cmd, text=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=errors) as guest:
    def request(op, **arguments):
        guest.stdin.write(json.dumps(dict(execute=op, arguments=arguments)) + "\n")
        guest.stdin.flush()
        while True:
            message = json.loads(guest.stdout.readline())
            if "error" in message:
                raise RuntimeError(message)
            if "return" in message:
                return

    def key(*keys):
        request("send-key", keys=[dict(type="qcode", data=k) for k in keys], **{"hold-time": 100})
        time.sleep(.25)

    def type_text(text):
        for char in text:
            if char.isupper() or char in "_>":
                key("shift", {"_": "minus", ">": "dot"}.get(char, char.lower()))
            else:
                key({" ": "spc", "/": "slash", "-": "minus", ".": "dot", "=": "equal", "\n": "ret"}.get(char, char))

    def wait(marker, timeout=150):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if serial.exists() and marker in serial.read_text(errors="replace"):
                return
            if guest.poll() is not None:
                break
            time.sleep(.25)
        raise RuntimeError(marker)

    try:
        request("qmp_capabilities")
        if args.expect_held_description:
            wait("[QT20-FIXTURE] shutdown rejected with description retained", timeout=300)
            observed = serial.read_text(errors="replace")
            assert "[VFS-SHUTDOWN] before descriptions=1 refs=1" in observed
            assert "[VFS-SHUTDOWN] timed out" in observed
            assert "[ACPI] Writing S5" not in observed and guest.poll() is None
            raise SystemExit(0)
        if args.cycles:
            wait("[RUNTIME-CYCLES] complete cycles=100", timeout=900)
            assert serial.read_text(errors="replace").count("[RUNTIME-CYCLES] settled") == 100
        else:
            wait("[RUNTIME] publication failed" if args.altered else "[RUNTIME] verified resource published",
                 timeout=420 if args.linux_mmap or args.qalculate or session_test else 150)
        if args.pre_login_shutdown:
            wait("[VFS-SHUTDOWN] settlement confirmed before ACPI S5")
            assert guest.wait(timeout=20) == 0
            raise SystemExit(0)
        wait("[init] Name server: listening")
        wait("[LOGIN-TUI] input ready")
        wait("[SESSION-CONFIG] ELIGIBLE_BUNDLES PASS")
        key("ret")
        type_text("root\n")
        wait("[SESSION] switched to F2 GraphicalDesktop")
        if session_test:
            import re
            import sys
            from PIL import Image
            sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
            from helios_wayland_gate import pattern, pixel_hash, PIXEL_HASHES
            wait("[WAYLAND] ready ", timeout=30)
            address = re.search(r"\[WAYLAND\] ready (/run/user/[0-9]+/wayland-[0-9]+-[0-9]+)",
                                serial.read_text(errors="replace")).group(1)
            key("meta_l", "k")
            type_text("terminal\n")
            wait("shell_spawned", timeout=40)
            time.sleep(2)
            type_text("/mnt/wlclient\n")
            for frame in (1, 2):
                wait(f"[WL-CLIENT] capture frame {frame}", timeout=45)
                shot = (args.output / f"frame-{frame}.ppm").resolve()
                deadline = time.monotonic() + 3
                while True:
                    request("screendump", filename=str(shot))
                    image = Image.open(shot).convert("RGB")
                    origin = pattern(image, frame)
                    if origin and pixel_hash(image, origin) == PIXEL_HASHES[False][frame-1]:
                        break
                    if time.monotonic() >= deadline:
                        raise AssertionError(f"frame {frame} pixel mismatch")
                    time.sleep(.1)
            wait("[WL-FIXTURE] SGP close returned")
            if args.size_drag:
                from helios_size_drag import exercise
                type_text("export LD_LIBRARY_PATH=/mnt/qt/lib\n")
                type_text("/mnt/wlround drag\n")
                wait("[WAYLAND] title=Size fixture")
                try:
                    exercise(request, args.output)
                except (AssertionError, RuntimeError) as error:
                    (args.output / "drag-error.txt").write_text(str(error))
                wait("name='wlround' reason=exit", timeout=130)
            if args.regions:
                type_text("export LD_LIBRARY_PATH=/mnt/qt/lib\n")
                type_text("/mnt/wlround regions\n")
                wait("name='wlround' reason=exit", timeout=120)
                observed = serial.read_text(errors="replace").split("/mnt/wlround fg pid=", 1)[1]
                assert "name='wlround' reason=exit code=0" in observed
                for marker, count in (
                    ("committed surface=3 input=Some(2166136261) opaque=811c9dc5", 2),
                    ("committed surface=3 input=Some(2533597154) opaque=811c9dc5", 2),
                    ("committed surface=5 input=None opaque=97039fe2", 2),
                    ("committed surface=3 input=None opaque=811c9dc5", 2),
                    ("committed surface=5 input=None opaque=811c9dc5", 2),
                    ("disconnect: invalid wl_region", 1),
                    ("disconnect: region rectangle limit", 1),
                    ("client teardown objects=5 regions=1 surfaces=2", 2),
                ):
                    assert observed.count(marker) == count, marker
            if args.sizes:
                type_text("export LD_LIBRARY_PATH=/mnt/qt/lib\n")
                type_text("/mnt/wlround sizes\n")
                deadline = time.monotonic() + 120
                while time.monotonic() < deadline:
                    exits = re.findall(r"name='wlround' reason=exit code=(-?\d+)",
                                       serial.read_text(errors="replace"))
                    if len(exits) == 1 + int(args.regions):
                        (args.output / "sizes.exit").write_text(exits[-1])
                        break
                    time.sleep(.25)
                else:
                    raise RuntimeError("size fixture did not exit")
            if args.session_roundtrip:
                type_text("export LD_LIBRARY_PATH=/mnt/qt/lib\n")
                type_text("/mnt/wlround\n")
                wait("name='wlround' reason=exit", timeout=120)
                request("screendump", filename=str((args.output / "roundtrip.ppm").resolve()))
                type_text("/mnt/pollwait\n")
                wait("/mnt/pollwait fg pid=", timeout=90)
                poll_pid = re.search(r"/mnt/pollwait fg pid=(\d+)", serial.read_text(errors="replace")).group(1)
                wait(f"process_mark_finished pid={poll_pid} name='pollwait'", timeout=90)
            if args.geometry:
                observed = serial.read_text(errors="replace").count("name='wlround' reason=exit code=")
                type_text("export LD_LIBRARY_PATH=/mnt/qt/lib\n")
                type_text("/mnt/wlround geometry\n")
                deadline = time.monotonic() + 90
                while time.monotonic() < deadline:
                    exits = re.findall(r"name='wlround' reason=exit code=(-?\d+)",
                                       serial.read_text(errors="replace"))
                    if len(exits) > observed:
                        (args.output / "geometry.exit").write_text(exits[-1])
                        break
                    time.sleep(.25)
                else:
                    raise RuntimeError("geometry fixture did not exit")
        if args.session_wayland:
            for setting in ("LD_LIBRARY_PATH=/mnt/qt/lib", "QT_QPA_PLATFORM=wayland",
                            "QT_QPA_PLATFORM_PLUGIN_PATH=/run", "QT_PLUGIN_PATH=/run", "QT_DEBUG_PLUGINS=1",
                            "QT_QUICK_BACKEND=software", "WAYLAND_DEBUG=1",
                            "QALCULATE_DEFINITIONS_DIR=/mnt/qt/share/qalculate"):
                type_text("export " + setting + "\n")
            startup_offset = serial.stat().st_size
            type_text("/mnt/qt/qalculate-qt 2> /tmp/qtstderr\n")
            wait("'qalculate-qt' idx=", timeout=120)
            if args.geometry:
                deadline = time.monotonic() + 180
                while time.monotonic() < deadline:
                    startup = serial.read_bytes()[startup_offset:].decode(errors="replace")
                    if "name='qalculate-qt' reason=exit" in startup:
                        break
                    if "[WL-FIXTURE] SGP commit returned" in startup:
                        time.sleep(.5)
                        request("screendump", filename=str((args.output / "qalculate-live.ppm").resolve()))
                        key("ctrl", "c")
                        break
                    time.sleep(.25)
            wait("name='qalculate-qt' reason=exit", timeout=180 if args.geometry else 3000)
            request("screendump", filename=str((args.output / "qalculate.ppm").resolve()))
            type_text("cat /tmp/qtstderr\n")
            time.sleep(2)
            request("screendump", filename=str((args.output / "qt-stderr.ppm").resolve()))
            for needle in ("libxdg-shell", "xdg_wm_base", "wl_surface", "xdg_toplevel"):
                type_text("grep " + needle + " /tmp/qtstderr\n")
                time.sleep(1)
                request("screendump", filename=str((args.output / (needle + ".ppm")).resolve()))
        key("ctrl", "f1")
        wait("[SESSION] switched to F1 TTY/Login")
        type_text("root")
        key("tab")
        key("spc")
        key("ret")
        wait("[TTY-IPC] shell cap lookup succeeded")
        if session_test:
            type_text("/mnt/wlclient " + address + "\n")
            wait("[WL-CLIENT] unrelated session refused")
            assert "name='wayland' reason=" not in serial.read_text(errors="replace")
            session_id = address.rsplit("/", 1)[1].split("-")[1]
            type_text("sunlight-sessionctl logout " + session_id + "\n")
            wait("[SESSION-FOUNDATION] LOGOUT PASS", timeout=30)
            type_text("stat " + address.rsplit("/", 1)[0] + "\n")
            wait("exit: stat " + address.rsplit("/", 1)[0] + " -> 1")
            if args.session_lifecycle:
                for command, status in (("/mnt/muslprobe", 42), ("/mnt/dsoprobe", 42),
                                        ("/mnt/abortcheck default", 134), ("/mnt/abortcheck blocked", 134),
                                        ("/mnt/abortcheck ignored", 134)):
                    type_text(command + "\n")
                    wait(f"exit: {command} -> {status}")
        elif args.altered:
            for name in ("/run/runtime-resource", "/root/.runtime-resource.stage"):
                type_text(f"stat {name}\n")
                wait(f"exit: stat {name} -> 1")
        elif args.qalculate:
            type_text("cmp /mnt/qt/plugins/platforms/libqwayland.so /run/libqwayland.so\n")
            wait("exit: cmp /mnt/qt/plugins/platforms/libqwayland.so /run/libqwayland.so -> 0")
            for setting in ("LD_LIBRARY_PATH=/mnt/qt/lib", "QT_QPA_PLATFORM=wayland",
                            "QT_QPA_PLATFORM_PLUGIN_PATH=/run", "QT_DEBUG_PLUGINS=1"):
                type_text("export " + setting + "\n")
            launch = "/mnt/qt/qalculate-qt 2> /tmp/qtstderr"
            type_text(launch + "\n")
            wait("exit: " + launch + " ->", timeout=3000)
            type_text("cat /tmp/qtstderr\n")
            wait("exit: cat /tmp/qtstderr -> 0")
            request("screendump", filename=str((args.output / "qt-stderr.ppm").resolve()))
        elif args.linux_mmap:
            fixture = "/mnt/mapguest /run/runtime-resource"
            for command, status in ((fixture, 0), (fixture + " exit", 0),
                                    (fixture + " store", 139), (fixture + " exec", 0)):
                type_text(command + "\n")
                wait(f"exit: {command} ->")
                assert f"exit: {command} -> {status}" in serial.read_text(errors="replace")
            for command, status in (("/mnt/muslprobe", 42), ("/mnt/dsoprobe", 42),
                                    ("/mnt/abortcheck default", 134), ("/mnt/abortcheck blocked", 134),
                                    ("/mnt/abortcheck ignored", 134)):
                type_text(command + "\n")
                wait(f"exit: {command} -> {status}")
        elif args.retirement:
            probes = (("/mnt/authdeny", 0), ("stat /run/runtime-resource", 1),
                      ("/mnt/muslprobe", 42), ("/mnt/dsoprobe", 42),
                      ("/mnt/nodso/dsoprobe", 127), ("/mnt/abortcheck default", 134),
                      ("/mnt/abortcheck blocked", 134), ("/mnt/abortcheck ignored", 134))
            for command, status in probes[:args.probe_count]:
                type_text(command + "\n")
                wait(f"exit: {command} -> {status}")
        else:
            type_text("cmp /mnt/mapdata /run/runtime-resource\n")
            wait("exit: cmp /mnt/mapdata /run/runtime-resource -> 0")
        type_text("shutdown\n")
        wait("[VFS-SHUTDOWN] settlement confirmed before ACPI S5")
        assert guest.wait(timeout=20) == 0
        if args.sizes:
            assert (args.output / "sizes.exit").read_text() == "0", "size fixture failed"
        if args.geometry:
            assert (args.output / "geometry.exit").read_text() == "0", "geometry fixture failed"
        if args.size_drag:
            assert (args.output / "drag-pass.txt").is_file(), "native size drag failed"
            assert "name='wlround' reason=exit code=0" in serial.read_text(errors="replace")
        if args.session_roundtrip:
            observed = serial.read_text(errors="replace")
            for name in ("wlround", "pollwait"):
                pid = re.search(rf"/mnt/{name} fg pid=(\d+)", observed).group(1)
                assert f"process_mark_finished pid={pid} name='{name}' reason=exit code=0" in observed, name
            for lease in (1, 2):
                assert f"released lease={lease}" in observed
                assert re.search(rf"pre-S5 parent={lease} status=Vacant .*unresolved=false", observed)
            assert "pre-S5 descriptions=0 refs=0" in observed and "[ACPI] Writing S5" in observed
    finally:
        if guest.poll() is None:
            guest.terminate()
