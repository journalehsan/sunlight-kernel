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
mode.add_argument("--expect-held-description", action="store_true")
mode.add_argument("--pre-login-shutdown", action="store_true",
                  help="expect the diagnostic init to shut down after lifecycle cycles")
parser.add_argument("--accel", choices=("tcg", "kvm"), default="tcg")
parser.add_argument("--smp", type=int, choices=(1, 2, 4), default=1)
parser.add_argument("--cycles", action="store_true")
parser.add_argument("--probe-count", type=int, choices=range(9), default=8,
                    help="run only this many retirement regression probes before shutdown")
args = parser.parse_args()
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
            key({" ": "spc", "/": "slash", "-": "minus", ".": "dot", "\n": "ret"}.get(char, char))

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
            wait("[RUNTIME] publication failed" if args.altered else "[RUNTIME] verified resource published")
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
        key("ctrl", "f1")
        wait("[SESSION] switched to F1 TTY/Login")
        type_text("root")
        key("tab")
        key("spc")
        key("ret")
        wait("[TTY-IPC] shell cap lookup succeeded")
        if args.altered:
            for name in ("/run/runtime-resource", "/root/.runtime-resource.stage"):
                type_text(f"stat {name}\n")
                wait(f"exit: stat {name} -> 1")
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
    finally:
        if guest.poll() is None:
            guest.terminate()
