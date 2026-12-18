"""Generate original AVI clips and independent packet references under target/."""
import hashlib
import io
import json
import struct
import subprocess
from pathlib import Path

import PIL
from PIL import Image, ImageDraw

ROOT = Path("target/media03b")


def tables(data):
    offset = 2
    markers = {}
    while True:
        assert data[offset] == 255
        code = data[offset + 1]
        size = int.from_bytes(data[offset + 2:offset + 4], "big")
        body = data[offset + 4:offset + 2 + size]
        offset += size + 2
        if code in (196, 219):
            ids = markers.setdefault("DHT" if code == 196 else "DQT", [])
            while body:
                ids.append(body[0])
                body = body[17 + sum(body[1:17]) if code == 196 else 65:]
        elif code == 192:
            markers["SOF0"] = body[0]
            markers["quant"] = list(body[8::3])
        elif code == 221:
            markers["restart"] = int.from_bytes(body, "big")
        elif code == 218:
            markers["huffman"] = list(body[2:1 + body[0] * 2:2])
            return markers


def generate(name, rate, count, size=(320, 240)):
    path = ROOT / (name + ".AVI")
    args = ["ffmpeg", "-v", "error", "-y", "-f", "image2pipe", "-framerate", rate,
            "-c:v", "mjpeg", "-i", "-"]
    if name == "PCM":
        args += ["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=8000",
                 "-map", "1:a", "-map", "0:v", "-shortest", "-c:a", "pcm_s16le"]
    args += (["-c:v", "mjpeg", "-threads", "1", "-q:v", "4"]
             if name == "WIDE" else ["-c:v", "copy"])
    args += ["-fflags", "+bitexact", str(path)]
    frames = io.BytesIO()
    for index in range(count):
        image = Image.new("RGB", size, (20 + index * 13 % 140, 40, 100))
        draw = ImageDraw.Draw(image)
        left = 16 + (index * 41) % 240
        draw.rectangle((left, 48, left + 48, 176), fill=(255, 190, 50))
        for bit in range(7):
            if index & (1 << bit):
                draw.rectangle((32 + bit * 36, 192, 60 + bit * 36, 219), fill="white")
        image.save(frames, format="JPEG", quality=85, subsampling=2)
    subprocess.run(args, input=frames.getvalue(), check=True)
    if name == "ODD":
        data = bytearray(path.read_bytes())
        offset = data.index(b"JUNK")
        length = struct.unpack_from("<I", data, offset + 4)[0]
        assert length % 2 == 0
        data[offset:offset + 8] = struct.pack("<4sI", b"zzzz", length - 1)
        path.write_bytes(data)
    data = path.read_bytes()
    probe = json.loads(subprocess.check_output([
        "ffprobe", "-v", "error", "-show_packets", "-show_streams", "-show_data_hash",
        "sha256", "-of", "json", str(path)]))
    packets = []
    profiles = []
    for packet in probe["packets"]:
        if packet["codec_type"] != "video":
            continue
        start, length = int(packet["pos"]), int(packet["size"])
        payload = data[start:start + length]
        digest = hashlib.sha256(payload).hexdigest()
        assert packet["data_hash"] == "SHA256:" + digest
        profile = tables(payload)
        if profile not in profiles:
            profiles.append(profile)
        packets.append([start, length, packet["pts"], digest])
    assert len(set(row[-1] for row in packets)) == count == len(packets)
    assert any(row[1] % 2 for row in packets) or name != "ODD"
    return dict(command=args, sha256=hashlib.sha256(data).hexdigest(), bytes=len(data),
                streams=probe["streams"], packets=packets, profiles=profiles)


if __name__ == "__main__":
    ROOT.mkdir(parents=True, exist_ok=True)
    clips = dict(MAIN=generate("MAIN", "24", 120), WIDE=generate("WIDE", "30", 5, (640, 360)),
                 FRAC=generate("FRAC", "24000/1001", 6), PCM=generate("PCM", "25", 16),
                 ONE=generate("ONE", "24", 1), ODD=generate("ODD", "30000/1001", 6))
    version = subprocess.check_output(["ffmpeg", "-version"], text=True).splitlines()[0]
    single = (ROOT / "ONE.AVI").read_bytes()
    (ROOT / "SHORT.AVI").write_bytes(single[:-1])
    offset = clips["ONE"]["packets"][0][0]
    (ROOT / "BAD.AVI").write_bytes(single[:offset] + b"xx" + single[offset + 2:])
    large = bytearray(single[:offset - 4])
    large.extend(struct.pack("<I", 1048578) + bytes(1048578))
    struct.pack_into("<I", large, 4, len(large) - 8)
    struct.pack_into("<I", large, offset - 16, len(large) - offset + 12)
    (ROOT / "LARGE.AVI").write_bytes(large)
    (ROOT / "fixtures.json").write_text(json.dumps(dict(
        ffmpeg=version, pillow=PIL.__version__, clips=clips), indent=2) + "\n")
