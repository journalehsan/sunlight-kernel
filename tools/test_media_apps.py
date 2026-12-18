#!/usr/bin/env python3
"""Collect native MEDIA-02A application evidence in an isolated QEMU guest."""

import argparse
import json
import re
import subprocess
import threading
import time
from pathlib import Path

from voice_recorder_qmp import Qmp


def move_pointer(qmp, destination, screenshot):
    from PIL import Image

    templates = []
    for name, hot_x, hot_y in (
        ("pointer", 3, 2), ("hand", 14, 3), ("resize-h", 16, 16),
        ("resize-v", 16, 16), ("resize-nwse", 16, 16), ("resize-nesw", 16, 16),
        ("move", 16, 16), ("text", 16, 15), ("wait", 16, 16), ("question", 2, 2),
    ):
        with Image.open(f"assets/cursors/{name}.tga") as sprite:
            cursor = sprite.convert("RGBA")
        points = [(x, y, pixel[:3]) for y in range(cursor.height) for x in range(cursor.width)
                  if (pixel := cursor.getpixel((x, y)))[3] == 255]
        if not points:
            continue
        anchor = max(points, key=lambda point: sum(point[2]))
        templates.append((cursor.size, points, anchor, hot_x, hot_y))

    def position():
        qmp.call("screendump", {"filename": str(screenshot)})
        with Image.open(screenshot) as frame:
            pixels = frame.load()
            rgb = frame.tobytes()
            for (width, height), points, (anchor_x, anchor_y, color), hot_x, hot_y in templates:
                needle = bytes(color)
                index = rgb.find(needle)
                while index >= 0:
                    if index % 3 == 0:
                        left = (index // 3) % frame.width - anchor_x
                        top = (index // 3) // frame.width - anchor_y
                        if (0 <= left <= frame.width - width and 0 <= top <= frame.height - height
                                and all(pixels[left + x, top + y] == rgb for x, y, rgb in points)):
                            return left + hot_x, top + hot_y
                    index = rgb.find(needle, index + 1)
        raise RuntimeError("guest pointer is absent from screendump")

    gain = [1.5, 1.5]
    before = position()
    for _ in range(40):
        distance = [target - current for target, current in zip(destination, before)]
        axis = max(range(2), key=lambda index: abs(distance[index]))
        if abs(distance[axis]) <= 3:
            return
        amount = min(100, max(1, round(abs(distance[axis]) / gain[axis])))
        delta = [0, 0]
        delta[axis] = amount if distance[axis] > 0 else -amount
        qmp.call("human-monitor-command", {"command-line": f"mouse_move {delta[0]} {delta[1]}"})
        time.sleep(0.25)
        after = position()
        moved = abs(after[axis] - before[axis])
        if moved:
            gain[axis] = max(0.1, moved / amount)
        before = after
    raise RuntimeError(f"pointer at {before}, expected {destination}")


def run(options):
    out = options.out.resolve()
    out.mkdir(parents=True)
    serial = out / "serial.log"
    socket = out / "qmp.sock"
    actions = []
    for label in ("BOOT", "MEDIA"):
        subprocess.run(
            ["mkfs.fat", "-F", "32", "-n", label, "-C", out / f"{label}.raw", "65536"],
            check=True,
        )
    for source, name in (
        ("assets/sounds/melody-mina-sample-48k-stereo.wav", "SAMPLE.WAV"),
        ("assets/sounds/melody-mina-test-48k-stereo.ogg", "SAMPLE.OGG"),
    ):
        subprocess.run(["mcopy", "-i", out / "MEDIA.raw", source, f"::{name}"], check=True)
    if options.mp3:
        subprocess.run(
            ["mcopy", "-i", out / "MEDIA.raw", options.mp3, "::SAMPLE.MP3"], check=True
        )
    if options.mina:
        subprocess.run(["mcopy", "-i", out / "MEDIA.raw", options.mina, "::MINA.ELF"], check=True)
    if options.replacements:
        subprocess.run(["mmd", "-i", out / "MEDIA.raw", "::Music"], check=True)
        for name, frequency, seconds, codec in (
            ("A.WAV", 503, 9, "pcm_s16le"),
            ("B.OGG", 863, 5, "libvorbis"),
            ("C.MP3", 1279, 3, "libmp3lame"),
        ):
            fixture = out / name
            subprocess.run(
                ["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                 f"sine=frequency={frequency}:sample_rate=48000:duration={seconds}",
                 "-ac", "2", "-codec:a", codec, fixture],
                check=True,
            )
            subprocess.run(["mcopy", "-i", out / "MEDIA.raw", fixture, f"::Music/{name}"], check=True)
        for name in ("D.TXT", "E.WAV"):
            (out / name).write_bytes(b"invalid media fixture\n")
            subprocess.run(["mcopy", "-i", out / "MEDIA.raw", out / name, f"::Music/{name}"], check=True)
    backend = options.audio or f"wav,id=snd0,path={out / 'output.wav'},out.frequency=48000"
    command = [
        "qemu-system-x86_64", "-accel", options.accel, "-smp", str(options.cpus),
        "-m", "2048", "-display", "none", "-nic", "none", "-boot", "d",
        "-cdrom", str(options.iso.resolve()), "-serial", f"file:{serial}",
        "-qmp", f"unix:{socket},server=on,wait=off",
        "-device", "virtio-rng-pci,disable-modern=on",
        "-audiodev", backend, "-device", "intel-hda", "-device", "hda-micro,audiodev=snd0",
        "-no-reboot",
    ]
    pointer = "usb-mouse" if options.controls or options.volume else "usb-tablet"
    command.extend(["-device", "qemu-xhci,id=xhci", "-device", f"{pointer},bus=xhci.0"])
    for label, address in (("BOOT", "0xa"), ("MEDIA", "0xb")):
        command.extend([
            "-drive", f"file={out / (label + '.raw')},format=raw,if=none,id={label},snapshot=on",
            "-device", f"virtio-blk-pci,drive={label},disable-modern=on,addr={address}",
        ])
    report = {"command": command, "actions": actions, "status": "FAIL"}
    observations = []
    monitor_stop = threading.Event()

    def observe_capture():
        capture = out / "output.wav"
        last = (None, None)
        while not monitor_stop.wait(0.01):
            current = tuple(path.stat().st_size if path.exists() else 0 for path in (serial, capture))
            if current != last:
                observations.append((time.monotonic(), *current))
                last = current

    monitor = threading.Thread(target=observe_capture) if options.capture_timeline else None
    if monitor:
        monitor.start()
    try:
        with (out / "qemu.log").open("wb") as log, subprocess.Popen(
            command, stdout=log, stderr=subprocess.STDOUT,
        ) as guest:
            def read():
                return serial.read_text(errors="replace") if serial.exists() else ""

            def wait(pattern, offset=0, timeout=60):
                deadline = time.monotonic() + timeout
                while guest.poll() is None and time.monotonic() < deadline:
                    if match := re.search(pattern, read()[offset:]):
                        return match
                    time.sleep(0.2)
                raise RuntimeError(f"Missing {pattern!r}; QEMU exit: {guest.poll()}")

            def key(*names):
                qmp.call("send-key", {
                    "keys": [{"type": "qcode", "data": name} for name in names],
                    "hold-time": 60,
                })
                time.sleep(0.16)

            def enter(value):
                for char in value:
                    if char.isupper():
                        key("shift", char.lower())
                    elif char == '"':
                        key("shift", "apostrophe")
                    else:
                        key({
                            "/": "slash", ".": "dot", " ": "spc", "=": "equal",
                            "-": "minus", "\n": "ret",
                        }.get(char, char))

            def shot(name):
                qmp.call("screendump", {"filename": str(out / f"{name}.ppm")})

            def mark(name):
                capture = out / "output.wav"
                actions.append({
                    "name": name, "offset": len(read()), "wall": time.monotonic(),
                    "capture_bytes": capture.stat().st_size if capture.exists() else None,
                })
                (out / "results.json").write_text(json.dumps(report, indent=2) + "\n")
                return actions[-1]["offset"]

            def click(x, y):
                move_pointer(qmp, (x, y), out / "pointer.ppm")
                for mask in (1, 0):
                    qmp.call("human-monitor-command", {"command-line": f"mouse_button {mask}"})
                    time.sleep(0.35)

            def replace_track():
                for _ in range(4):
                    key("shift", "tab")
                offset = mark("open another track")
                key("spc")
                wait(r"Sunlight Dialog phase=window_visible_on_screen", offset)
                shot("open-dialog")
                key("down")
                key("ret")
                wait(r"\[MEDIA\]\[action\] command=1 state=Ready generation=2", offset)
                wait(r"\[MEDIA\]\[eof\]", offset)
                shot("replacement-ended")

            def qualify_replacements(offset):
                wait(r"\[MEDIA\]\[first-submit\]", offset)
                for _ in range(4):
                    key("shift", "tab")
                generation = 1

                def picker(label):
                    opened = mark(label)
                    key("spc")
                    wait(r"Sunlight Dialog phase=window_visible_on_screen", opened, 12)
                    return opened

                def selection(row, name, state="Ready", snapshot=False):
                    nonlocal generation
                    opened = picker(f"select {name}")
                    if snapshot:
                        shot(f"picker-{generation}")
                    key("up")
                    for _ in range(row + 2):
                        key("down")
                    key("ret")
                    generation += 1
                    wait(rf"\[MELODY-MINA\]\[picked\] path=/mnt/Music/{re.escape(name)}", opened, 12)
                    action = wait(
                        rf"\[MEDIA\]\[action\] command=1 state={state} generation={generation} "
                        r"seek_epoch=\d+ position_ms=0 command_ms=\d+ duration_ms=(\d+)",
                        opened, 12,
                    )
                    actions[-1].update(generation=generation, duration_ms=int(action[1]))
                    if state == "Ready":
                        wait(rf"\[MEDIA\]\[action\] command=2 state=Playing generation={generation}", opened, 12)
                        wait(r"\[MEDIA\]\[first-submit\]", opened, 12)
                    return opened

                selection(1, "B.OGG", snapshot=True)
                for _ in range(4):
                    key("tab")
                paused = mark("pause Ogg")
                key("spc")
                wait(r"\[MEDIA\]\[action\] command=3 state=Paused generation=2", paused, 12)
                for _ in range(4):
                    key("shift", "tab")
                mp3 = selection(2, "C.MP3")
                wait(r"\[MEDIA\]\[eof\]", mp3, 12)
                selection(0, "A.WAV")
                cancelled = picker("cancel picker")
                key("esc")
                wait(r"\[MELODY-MINA\]\[picker-cancelled\]", cancelled, 12)
                selection(0, "A.WAV")
                blocked = picker("attempt filtered TXT")
                key("up")
                for _ in range(5):
                    key("down")
                key("ret")
                shot("unsupported-type")
                key("esc")
                wait(r"\[MELODY-MINA\]\[picker-cancelled\]", blocked, 12)
                if "[MELODY-MINA][picked]" in read()[blocked:]:
                    raise RuntimeError("Unsupported TXT passed the picker filter")
                selection(4, "E.WAV", state="Error")
                tracks = ((0, "A.WAV"), (1, "B.OGG"), (2, "C.MP3"))
                for index in range(options.replacements - 4):
                    selection(*tracks[index % len(tracks)])
                shot("replacements-complete")
                report["successful_replacements"] = options.replacements

            def transport():
                def action(name, command_number, state, key_or_click, *, epoch=None, position=None):
                    offset = mark(name)
                    key_or_click()
                    result = wait(
                        rf"\[MEDIA\]\[action\] command={command_number} state={state} "
                        r"generation=(\d+) seek_epoch=(\d+) position_ms=(\d+)", offset, 12
                    )
                    generation, seek_epoch, pos = map(int, result.groups())
                    if epoch is not None and epoch != seek_epoch:
                        raise RuntimeError(f"{name}: unexpected seek epoch {seek_epoch}")
                    if position is not None and not position[0] <= pos <= position[1]:
                        raise RuntimeError(f"{name}: unexpected position {pos}")
                    actions[-1].update(generation=generation, seek_epoch=seek_epoch, position_ms=pos)
                    shot(name)

                ready = mark("played")
                wait(r"\[MEDIA\]\[playback\]", ready)
                action("pause", 3, "Paused", lambda: key("spc"), position=(1, 5999))
                time.sleep(0.6)
                action("resume", 2, "Playing", lambda: key("spc"))
                key("shift", "tab")
                key("shift", "tab")
                action("stop", 4, "Ready", lambda: key("spc"), position=(0, 0))
                key("tab")
                key("tab")
                action("restart", 2, "Playing", lambda: key("spc"), position=(0, 0))
                action("pause-after-restart", 3, "Paused", lambda: key("spc"), position=(0, 5999))
                action("seek-forward", 5, "Paused", lambda: click(924, 701), epoch=1,
                       position=(4390, 4870))
                action("seek-backward", 5, "Paused", lambda: click(448, 701), epoch=2,
                       position=(1000, 1400))

            def adjust_volume():
                offset = mark("set-volume")
                click(823, 759)
                click(613, 753)
                gain = wait(r"\[MEDIA\]\[volume\] local=([1-5]\d)\b", offset, 12)[1]
                actions[-1]["volume"] = int(gain)
                shot("volume-adjusted")

            try:
                wait(r"\[TTY\]  Login screen ready", timeout=120)
                wait(r"\[SESSION-FOUNDATION\] SERVICE_READY PASS")
                qmp = Qmp(str(socket))
                qmp.socket.settimeout(5)
                key("ret")
                enter("root\n")
                wait(r"\[VORTEX\] wallpaper decode ok")
                if options.no_boot_tone:
                    wait(r"\[AUDIOD\] ready")
                else:
                    wait(r"\[AUDIOD\] test-tone done")
                if options.accel == "tcg":
                    shot("desktop-before-terminal")
                key("meta_l", "k")
                if options.accel == "tcg":
                    shot("search-before-terminal")
                    time.sleep(1)
                enter("terminal\n")
                wait(r"Sunlight Terminal phase=window_visible_on_screen")
                enter("export HOME=/mnt\n" if options.replacements else "export HOME=/tmp\n")
                if options.replace_track:
                    offset = mark("prepare replacement fixture")
                    enter("mkdir /tmp/Music\n")
                    pid = wait(r"\[EXEC\] mkdir fg pid=(\d+)", offset)[1]
                    wait(rf"process_mark_finished pid={pid}\b [^\n]+ code=0", offset)
                    enter("cp /mnt/SAMPLE.OGG /tmp/Music/OTHER.OGG\n")
                    pid = wait(r"\[EXEC\] cp fg pid=(\d+)", offset)[1]
                    wait(rf"process_mark_finished pid={pid}\b [^\n]+ code=0", offset)
                if options.recorder:
                    offset = mark("open recorder")
                    enter("/bin/voice-recorder\n")
                    wait(r"Sunlight Voice Recorder phase=window_visible_on_screen", offset)
                    for index in range(options.record_sessions):
                        offset = mark(f"record {index}")
                        key("r")
                        result = wait(r"\[VOICE-RECORDER\] (started|error=Capture)", offset)
                        if result[1] == "error=Capture":
                            shot("capture-error")
                            break
                        time.sleep(3)
                        key("s")
                        wait(r"\[VOICE-RECORDER\] state=Recorded frames=[1-9]", offset)
                        shot(f"recorded-{index}")
                        key("spc")
                        wait(r"\[VOICE-RECORDER\] playback-ended", offset)
                        shot(f"preview-{index}")
                        if options.save and index == 0:
                            offset = mark("save recording")
                            key("a")
                            wait(r"Sunlight Dialog phase=window_visible_on_screen", offset)
                            key("ret")
                            saved = wait(r"\[VOICE-RECORDER\] saved file=(.+\.wav) frames=([1-9]\d*)", offset)
                            report["saved_file"] = saved[1]
                            report["saved_frames"] = int(saved[2])
                        if index + 1 < options.record_sessions:
                            offset = mark("new recording")
                            key("n")
                            if not options.save or index != 0:
                                wait(r"Sunlight Dialog phase=window_visible_on_screen", offset)
                                shot("discard-confirm")
                                key("tab")
                                key("ret")
                            wait(r"\[VOICE-RECORDER\] state=Idle", offset)
                    pid = wait(r"app=voice-recorder phase=app_main_started [^\n]*pid=(\d+)")[1]
                    if options.close_recording:
                        offset = mark("start third recording")
                        key("n")
                        wait(r"Sunlight Dialog phase=window_visible_on_screen", offset)
                        key("tab")
                        key("ret")
                        wait(r"\[VOICE-RECORDER\] state=Idle", offset)
                        key("r")
                        wait(r"\[VOICE-RECORDER\] state=Recording", offset)
                    offset = mark("close recorder")
                    key("esc")
                    wait(r"\[VOICE-RECORDER\] cleanup-complete", offset)
                    wait(rf"process_resource_cleanup_summary pid={pid}\b", offset)
                    shot("recorder-closed")
                    if saved_path := report.get("saved_file"):
                        offset = mark("play saved recording in Mina")
                        enter(f'/bin/melody-mina "{saved_path}"\n')
                        wait(r"\[MEDIA\]\[eof\]", offset)
                        shot("saved-playback")
                        key("esc")
                else:
                    for index, ext in enumerate(options.tracks.split(",")):
                        offset = mark(f"open {ext}")
                        executable = "/mnt/MINA.ELF" if options.mina else "/bin/melody-mina"
                        path = "/mnt/Music/A.WAV" if options.replacements else f"/mnt/SAMPLE.{ext}"
                        enter(f"{executable} {path}\n")
                        wait(r"Melody Mina phase=window_visible_on_screen", offset, 75)
                        shot(f"{index}-{ext}-visible")
                        if options.replacements:
                            qualify_replacements(offset)
                        elif options.controls:
                            transport()
                        elif options.volume:
                            wait(r"\[MEDIA\]\[eof\]", offset, 45)
                            adjust_volume()
                        elif options.replace_track:
                            wait(r"\[MEDIA\]\[eof\]", offset, 45)
                            replace_track()
                        elif options.close_playing:
                            wait(r"\[MEDIA\]\[playback\]", offset, 45)
                        else:
                            outcome = wait(r"\[MEDIA\]\[eof\]|\[MELODY-MINA\]\[media-error\]", offset, 45)
                            mark(f"{ext} {outcome[0]}")
                            shot(f"{index}-{ext}-result")
                        pid = wait(r"app=melody-mina phase=app_main_started [^\n]*pid=(\d+)", offset)[1]
                        close_offset = mark(f"close {ext} pid={pid}")
                        key("esc")
                        wait(rf"process_resource_cleanup_summary pid={pid}\b", close_offset, 25)
                        shot(f"{index}-{ext}-closed")
                if options.capture_timeline:
                    time.sleep(1)
                qmp.call("quit")
                guest.wait(timeout=10)
                report["status"] = "COLLECTED"
            finally:
                if guest.poll() is None:
                    guest.terminate()
                    guest.wait(timeout=10)
    except Exception as error:
        report["error"] = str(error)
        raise
    finally:
        if monitor:
            monitor_stop.set()
            monitor.join()
            (out / "capture-timeline.json").write_text(json.dumps(observations) + "\n")
        (out / "results.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("iso", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--accel", choices=("tcg", "kvm"), default="tcg")
    parser.add_argument("--cpus", type=int, choices=(1, 2, 4), default=2)
    parser.add_argument("--audio", help="QEMU audiodev argument with id=snd0")
    parser.add_argument("--no-boot-tone", action="store_true")
    parser.add_argument("--recorder", action="store_true")
    parser.add_argument("--save", action="store_true")
    parser.add_argument("--close-recording", action="store_true")
    parser.add_argument("--record-sessions", type=int, default=2)
    parser.add_argument("--tracks", default="WAV,OGG")
    parser.add_argument("--mp3", type=Path)
    parser.add_argument("--mina", type=Path, help="optional native Melody Mina ELF override")
    parser.add_argument("--close-playing", action="store_true")
    parser.add_argument("--capture-timeline", action="store_true")
    parser.add_argument("--controls", action="store_true")
    parser.add_argument("--volume", action="store_true")
    parser.add_argument("--replace-track", action="store_true")
    parser.add_argument("--replacements", type=int, default=0)
    options = parser.parse_args()
    if options.record_sessions < 1:
        parser.error("--record-sessions must be positive")
    if options.replacements and (options.replacements < 4 or options.tracks != "WAV" or not options.mina or options.recorder):
        parser.error("replacement matrix requires at least 4 replacements, --tracks WAV and --mina")
    if (options.controls or options.replace_track or options.volume) and (
        options.tracks != "WAV" or not options.mina or options.recorder
    ):
        parser.error("control and replacement tests require --tracks WAV and a trace-enabled --mina ELF")
    run(options)
