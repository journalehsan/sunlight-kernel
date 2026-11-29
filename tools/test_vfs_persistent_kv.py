#!/usr/bin/env python3
"""Qualify the embedded KV daemon across two isolated QEMU boots."""

import argparse
import pathlib
import struct
import subprocess
import zlib


def verify_records(image, name, expected, *, key_prefix=None):
    data = subprocess.check_output(["mtype", "-i", str(image), f"::sunlight-kv/{name}"])
    records = []
    while data:
        magic, version, flags, key, value, acl, crc = struct.unpack_from("<IHHIIII", data)
        end = 24 + key + value + acl
        assert (magic, version, flags) == (0xABCD1234, 1, 1)
        assert end <= len(data) and acl and zlib.crc32(data[24:end]) == crc
        record_key = data[24:24 + key]
        if key_prefix is None or record_key.startswith(key_prefix):
            records.append((record_key, data[24 + key:24 + key + value]))
        data = data[end:]
    assert records == expected, name


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    args = parser.parse_args()
    args.work.mkdir()
    iso = args.work / "guest.iso"
    disk = args.work / "state.raw"
    with (args.work / "setup.log").open("wb") as log:
        commands = [
            ["xorriso", "-indev", "target/sunlightos.iso", "-outdev", str(iso),
             "-map", str(args.elf), "/boot/sunlight-kernel.elf", "-boot_image", "any", "replay"],
            ["target/limine/bin/limine", "bios-install", str(iso)],
            ["mkfs.fat", "-F", "32", "-n", "SUNSTATE", "-C", str(disk), "65536"],
        ]
        for command in commands:
            subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, check=True)
    for boot, marker in enumerate(("first boot seed", "second boot recovery"), 1):
        serial_path = args.work / f"boot-{boot}.serial"
        with (args.work / f"boot-{boot}.qemu").open("wb") as log:
            subprocess.run([
                "qemu-system-x86_64", "-m", "2048M", "-smp", "1", "-cpu", "max",
                "-display", "none", "-no-reboot", "-nic", "none", "-boot", "d",
                "-cdrom", str(iso), "-serial", f"file:{serial_path}",
                "-drive", f"file={disk},format=raw,if=none,id=state,cache=writeback",
                "-device", "virtio-blk-pci,drive=state,disable-modern=on,addr=0xa",
            ], stdout=log, stderr=subprocess.STDOUT, check=True, timeout=90)
        serial = serial_path.read_text(errors="replace")
        for required in (f"[KV-PERSIST] {marker} PASS", "[KV-PERSIST] broker 1K/4K probe PASS",
                         "[VFS-SHUTDOWN] settlement confirmed before ACPI S5"):
            assert required in serial, (boot, required)
        assert "panicked at " not in serial and "KERNEL_PANIC" not in serial
        with (args.work / f"boot-{boot}.fsck").open("wb") as log:
            subprocess.run(["fsck.fat", "-n", str(disk)], stdout=log,
                           stderr=subprocess.STDOUT, check=True)
        verify_records(disk, "kv.store", [(b"public:c2k2b2", b"general-first-boot")])
        verify_records(disk, "broker.store", [
            (f"account-broker:uid:4294967295:probe-{size}".encode(), b"x" * size)
            for size in (1024, 4096)
        ])
    print("KV recovery, orderly shutdown, FAT integrity and closed-image records: PASS")


if __name__ == "__main__":
    main()
