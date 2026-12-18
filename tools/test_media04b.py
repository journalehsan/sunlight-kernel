"""Build diagnostic variants and run named, fresh MEDIA-04B guests."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess

import generate_media03b
from test_media04a import run

ROOT = Path("target/media04b")
FLAGS = "-C link-arg=-Tservices/user-space.ld -C relocation-model=static -C target-cpu=x86-64-v2 -C no-redzone"


def build(mode):
    binary = ROOT / (mode + ".elf")
    env = dict(os.environ, RUSTFLAGS=FLAGS, MEDIA_EXPERIMENT=mode[0])
    env.pop("MEDIA_REALTIME", None)
    env.pop("MEDIA_CLOSE", None)
    if mode.startswith("A-"):
        env["MEDIA_CLOSE"] = mode[2:].split("-")[0]
    with (ROOT / (mode + ".build")).open("x") as log:
        subprocess.run(["cargo", "build", "--release", "-p", "sunlight-media",
                        "--example", "native_timed"], check=True, stdout=log,
                       stderr=subprocess.STDOUT, env=env)
    shutil.copy2("target/x86_64-unknown-none/release/examples/native_timed", binary)


def attempt(spec):
    label, mode, clip, cpu, case = spec.split(":")
    root = {"MAIN": "target/media03b", "EXT": ROOT / "extended"}.get(clip, "target/media04a")
    fixture = "WIDE" if clip == "EXT" else clip
    print(label, flush=True)
    run(argparse.Namespace(out=ROOT / label, probe=ROOT / (mode + ".elf"),
                           iso=Path("target/media02b/reply.iso").resolve(),
                           host_pixels=Path(root), clip=fixture + ".AVI", case=case,
                           cpus=2 if cpu == "tcg" else int(cpu),
                           accel="tcg" if cpu == "tcg" else "kvm"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build", nargs="+")
    parser.add_argument("--extended", action="store_true")
    parser.add_argument("runs", nargs="*", help="label:mode:clip:cpus:case")
    args = parser.parse_args()
    ROOT.mkdir(parents=True, exist_ok=True)
    for variant in args.build or []:
        build(variant)
    if args.extended:
        generate_media03b.ROOT = ROOT / "extended"
        generate_media03b.ROOT.mkdir()
        info = generate_media03b.generate("WIDE", "30", 1800, (640, 360))
        (generate_media03b.ROOT / "fixture.json").write_text(json.dumps(info))
    for spec in args.runs:
        try:
            attempt(spec)
        except Exception as error:
            print(spec, error, flush=True)
