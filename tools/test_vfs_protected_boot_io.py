#!/usr/bin/env python3
"""Run the isolated protected boot ordinary I/O fixture and audit its closed images."""

import argparse
from collections import Counter
import hashlib
import pathlib
import re
import shutil
import subprocess
import time

from vfs_native_multi_virtio import configure_implicit

BOOT_PAYLOAD = b"Sunlight protected boot ordinary file payload\n"
OTHER_UPDATE = b"nonboot-payload\n"
MARKERS = (
    "[BOOT-IO] persistent kernel boot attachments=0",
    "committed parent=1",
    "[BOOT-IO] enumerate stat open read seek close and write denial PASS",
    "committed parent=2",
    "[BOOT-IO] independent nonboot file and mount isolation PASS",
    "[VFS-N1O] released lease=",
    "[BOOT-IO] boot readback after nonboot withdrawal PASS",
    "[BOOT-IO] Helios stat openat read seek close PASS",
    "[BOOT-IO] pre-poweroff service_descriptions=0 refs=0",
    "[BOOT-IO] pre-poweroff acknowledged service closes=8",
    "[BOOT-IO] all consumer acknowledgements complete",
)
PANIC_MARKERS = ("panicked at ", "Stop code: KERNEL_PANIC")


def verify_service_loss(serial):
    if (any(marker in serial for marker in PANIC_MARKERS)
            or "[BOOT-IO] persistent kernel boot attachments=0" not in serial
            or "[BOOT-LOSS] retiring VFS with two live descriptions" not in serial
            or serial.count("[BOOT-LOSS] stale read and new open rejected") != 2
            or "[BOOT-LOSS] descriptions closed" not in serial
            or "[VFS-SHUTDOWN] fault fixture descriptions=0 refs=0" not in serial):
        raise RuntimeError("missing live service-loss evidence or kernel panic")
    for parent in (1, 2):
        if (f"committed parent={parent}" not in serial
                or f"[VFS-SHUTDOWN] fault fixture parent={parent} status=Vacant committed=None "
                   "active_lease=false pending_blocks=0 transport_pending=false mapping_users=Some(0) "
                   "flush_pending=false retained_data=0 unresolved=false retained_dma=20480 "
                   "reclaimed_dma=0" not in serial):
            raise RuntimeError(f"parent {parent}: missing independent fault settlement")


def prepare(work, name, files):
    image = work / f"{name}.raw"
    subprocess.run(["mkfs.fat", "-F", "32", "-C", str(image), "65536"], check=True)
    if name == "boot":
        subprocess.run(["mmd", "-i", str(image), "::PROBE"], check=True)
    for path, data in files.items():
        seed = work / pathlib.Path(path).name
        seed.write_bytes(data)
        subprocess.run(["mcopy", "-i", str(image), str(seed), f"::{path}"], check=True)
    if name == "other":
        shutil.copyfile(image, work / "other-unmarked.fat")
        configure_implicit("raw", image, work / "other-unmarked.fat")
    shutil.copyfile(image, work / f"{name}.before")
    return image


def verify(work, name, files, changed_path=None, old=None):
    image = work / f"{name}.raw"
    with (work / f"{name}-fsck.log").open("wb") as log:
        subprocess.run(["fsck.fat", "-n", str(image)], stdout=log, stderr=subprocess.STDOUT, check=True)
        for path, expected in files.items():
            actual = subprocess.check_output(["mtype", "-i", str(image), f"::{path}"])
            if actual != expected:
                raise RuntimeError(f"{name}: unexpected contents of {path}")
        # The seeded file is unique and contiguous. Same-size writes must
        # change exactly its bytes, preserving the directory and allocation.
        before = (work / f"{name}.before").read_bytes()
        expected_image = before
        if changed_path is not None:
            if before.count(old) != 1:
                raise RuntimeError(f"{name}: ambiguous seeded payload location")
            expected_image = before.replace(old, files[changed_path], 1)
        actual_image = image.read_bytes()
        if actual_image != expected_image:
            raise RuntimeError(f"{name}: unexpected raw image delta")
        log.write(f"Before SHA-256 {hashlib.sha256(before).hexdigest()}\n".encode())
        log.write(f"After  SHA-256 {hashlib.sha256(actual_image).hexdigest()}\n".encode())
        log.write(b"Exact payloads and whole-image delta: PASS\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf", type=pathlib.Path)
    parser.add_argument("work", type=pathlib.Path)
    parser.add_argument("--delayed", action="store_true")
    parser.add_argument("--fault", choices=("publication", "service-loss"))
    args = parser.parse_args()
    work = args.work
    work.mkdir()
    iso = work / "guest.iso"
    with (work / "iso.log").open("wb") as log:
        subprocess.run([
            "xorriso", "-indev", "target/sunlightos.iso", "-outdev", str(iso),
            "-map", str(args.elf), "/boot/sunlight-kernel.elf", "-boot_image", "any", "replay",
        ], stdout=log, stderr=subprocess.STDOUT, check=True)
        subprocess.run(["target/limine/bin/limine", "bios-install", str(iso)],
                       stdout=log, stderr=subprocess.STDOUT, check=True)

    boot_seed = b"BOOT-OLD--------"
    other_seed = b"OTHER-OLD".ljust(len(OTHER_UPDATE), b"-")
    boot_files = {"HELLO.TXT": b"C2J3A native boot fixture\n",
                  "PROBE/DATA.TXT": BOOT_PAYLOAD, "PROBE/WRITE.TXT": boot_seed}
    other_files = {"OTHER.TXT": other_seed}
    drives = []
    for slot, (name, files) in enumerate((("boot", boot_files), ("other", other_files)), 10):
        image = prepare(work, name, files)
        drives += ["-drive", f"file={image},format=raw,if=none,id={name},cache=writeback",
                   "-device", f"virtio-blk-pci,drive={name},disable-modern=on,addr={slot:#x}"]
    with (work / "qemu.log").open("wb") as log:
        command = [
            "qemu-system-x86_64", "-m", "2048M", "-smp", "1", "-cpu", "max",
            "-display", "none", "-no-reboot", "-nic", "none", "-boot", "d",
            "-cdrom", str(iso), "-serial", f"file:{work / 'serial.log'}", *drives,
        ]
        if args.fault:
            with subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT) as guest:
                try:
                    deadline = time.monotonic() + 90
                    serial_path = work / "serial.log"
                    serial = ""
                    while guest.poll() is None and time.monotonic() < deadline:
                        if serial_path.exists():
                            serial = serial_path.read_text(errors="replace")
                            if any(marker in serial for marker in (
                                "[BOOT-FAULT] zero unresolved ownership", *PANIC_MARKERS,
                            )):
                                break
                        time.sleep(0.25)
                finally:
                    if guest.poll() is None:
                        guest.terminate()
                        guest.wait(timeout=10)
        else:
            subprocess.run(command, stdout=log, stderr=subprocess.STDOUT, check=True, timeout=90)
    serial = (work / "serial.log").read_text(errors="replace")
    if args.fault:
        verify(work, "boot", boot_files)
        verify(work, "other", other_files)
        if "[ACPI] Shutdown:" in serial or "[BOOT-FAULT] zero unresolved ownership" not in serial:
            raise RuntimeError("missing fault settlement evidence or unexpected S5")
        if args.fault == "publication":
            if ("[BOOT-FAILURE] compensated preparation; stale publication rejected" not in serial
                    or "[BOOT-FAILURE] ordinary launch admission rejected" not in serial
                    or "committed parent=1" in serial):
                raise RuntimeError("missing protected publication compensation evidence")
        else:
            verify_service_loss(serial)
        print("PASS: guest fault markers, settlement and both closed images")
        return
    position = 0
    shutdown_markers = (
        "[VFS-SHUTDOWN] before descriptions=0 refs=0",
        "[VFS-SHUTDOWN] synchronized lease=",
        "[VFS-SHUTDOWN] released lease=",
        "[VFS-SHUTDOWN] synchronized lease=",
        "[VFS-SHUTDOWN] released lease=",
        "[VFS-SHUTDOWN] service settlement complete",
        *(("[VFS-SHUTDOWN] acknowledgement held",
           "[VFS-SHUTDOWN] acknowledgement released") if args.delayed else ()),
        "[VFS-SHUTDOWN] pre-S5 descriptions=0 refs=0",
        "[VFS-SHUTDOWN] settlement confirmed before ACPI S5",
        "[ACPI] Shutdown:",
    )
    for marker in MARKERS + shutdown_markers:
        position = serial.index(marker, position) + len(marker)

    if serial.index("[ACPI] Shutdown:") < serial.index(shutdown_markers[-2]):
        raise RuntimeError("ACPI S5 preceded confirmed settlement")
    for parent in (1, 2):
        expected = (
            f"[VFS-SHUTDOWN] pre-S5 parent={parent} status=Vacant committed=None "
            "active_lease=false pending_blocks=0 transport_pending=false mapping_users=Some(0) "
            "flush_pending=false retained_data=0 unresolved=false retained_dma=20480 reclaimed_dma=0"
        )
        if expected not in serial:
            raise RuntimeError(f"parent {parent}: missing settled inventory")
        if f"[VFS-SHUTDOWN] before parent={parent} status=Active committed=Some(" not in serial:
            raise RuntimeError(f"parent {parent}: missing committed attachment at start")
    before_poweroff = serial.split("[VFS-SHUTDOWN] before descriptions=", 1)[0]
    installed = re.findall(r"installed service description pid=(\d+) linux=(true|false) fd=\d+ epoch=(\d+)",
                           before_poweroff)
    closed = re.findall(r"service close acknowledged pid=(\d+) epoch=(\d+) errno=0\b",
                        before_poweroff)
    if (len(installed) != 8 or sum(linux == "true" for _, linux, _ in installed) != 1
            or Counter((pid, epoch) for pid, _, epoch in installed) != Counter(closed)
            or "present=true service=true legacy=false" not in before_poweroff):
        raise RuntimeError("missing ordinary service descriptor ownership or close acknowledgements")
    other_files["OTHER.TXT"] = OTHER_UPDATE
    errors = []
    for name, files, path, old in (
        ("boot", boot_files, None, None),
        ("other", other_files, "OTHER.TXT", other_seed),
    ):
        try:
            verify(work, name, files, path, old)
        except (RuntimeError, subprocess.CalledProcessError) as error:
            errors.append(str(error))
    if errors:
        raise RuntimeError("\n".join(errors))
    print("PASS: ordinary I/O acknowledgements, guest ACPI and both closed images")


if __name__ == "__main__":
    main()
