#!/usr/bin/env python3
"""Find reference PCM windows in a 48 kHz stereo emulator capture (host NumPy + FFmpeg)."""

import argparse
import json
import struct
import subprocess
import wave

import numpy as np


def read_pcm(path, raw=False):
    if raw:
        with open(path, "rb") as stream:
            data = stream.read()
    else:
        with open(path, "rb") as stream:
            header = stream.read(44)
            qemu_header = (
                b"RIFF\0\0\0\0WAVEfmt " + struct.pack("<IHHIIHH", 16, 1, 2, 48000, 192000, 4, 16)
                + b"data\0\0\0\0"
            )
            if header == qemu_header:
                data = stream.read()
            else:
                stream.seek(0)
                with wave.open(stream, "rb") as wav:
                    if (wav.getframerate(), wav.getnchannels(), wav.getsampwidth()) != (48000, 2, 2):
                        raise ValueError("capture must be 48000 Hz stereo S16 PCM")
                    data = wav.readframes(wav.getnframes())
    return np.frombuffer(data, dtype="<i2").reshape(-1, 2)


def compare(capture, reference, positions, frames, start, stop):
    capture = capture[start:stop].astype(np.float64)
    count = len(capture)
    if count < frames:
        raise ValueError("capture search range shorter than the reference window")
    fft_size = 1 << (count + frames - 2).bit_length()
    spectrum = [np.fft.rfft(capture[:, channel], fft_size) for channel in range(2)]
    integral = np.r_[0, np.cumsum(np.square(capture).sum(axis=1))]
    energy = integral[frames:] - integral[:-frames]
    results = []
    for position in positions:
        template = reference[position:position + frames].astype(np.float64)
        power = np.square(template).sum()
        if len(template) != frames or power == 0:
            raise ValueError(f"invalid or silent reference window at {position}")
        dot = sum(
            np.fft.irfft(channel_spectrum * np.fft.rfft(template[::-1, channel], fft_size), fft_size)
            [frames - 1:count]
            for channel, channel_spectrum in enumerate(spectrum)
        )
        scores = dot / np.sqrt(power * np.maximum(energy, 1))
        scores[energy < power * 0.001] = 0
        offset = int(np.argmax(scores))
        gain = float(dot[offset] / power)
        error = capture[offset:offset + frames] - gain * template
        results.append({
            "reference_frame": position, "capture_frame": offset + start,
            "window_frames": frames, "correlation": float(scores[offset]),
            "gain": gain, "residual_rms_s16": float(np.sqrt(np.square(error).mean())),
        })
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("capture")
    parser.add_argument("reference")
    parser.add_argument("offsets", type=int, nargs="+")
    parser.add_argument("--frames", type=int, default=512)
    parser.add_argument("--start", type=int, default=0)
    parser.add_argument("--stop", type=int)
    parser.add_argument("--raw-capture", action="store_true")
    parser.add_argument("--min-correlation", type=float, default=0.99)
    parser.add_argument("--max-offset-spread", type=int)
    args = parser.parse_args()
    pcm = subprocess.check_output([
        "ffmpeg", "-nostdin", "-v", "error", "-i", args.reference,
        "-ar", "48000", "-ac", "2", "-f", "s16le", "-",
    ])
    capture = read_pcm(args.capture, args.raw_capture)
    reference = np.frombuffer(pcm, dtype="<i2").reshape(-1, 2)
    results = compare(capture, reference, args.offsets, args.frames, args.start, args.stop)
    offsets = [result["capture_frame"] - result["reference_frame"] for result in results]
    spread = max(offsets) - min(offsets)
    passed = all(result["correlation"] >= args.min_correlation for result in results) and (
        args.max_offset_spread is None or spread <= args.max_offset_spread
    )
    print(json.dumps({
        "status": "PASS" if passed else "FAIL",
        "capture_frames": len(capture), "reference_frames": len(reference),
        "offset_spread_frames": spread, "windows": results,
    }, indent=2))
    return 0 if passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
