#!/usr/bin/env python3
"""Run the isolated protected boot ordinary I/O fixture and audit its closed images."""

import argparse
from collections import Counter
from datetime import datetime
import hashlib
import pathlib
import re
import shutil
import subprocess
import time

BOOT_PAYLOAD = b"Sunlight protected boot ordinary file payload\n"
OTHER_UPDATE = b"nonboot-payload\n"
MARKERS = (
    "[BOOT-IO] persistent kernel boot attachments=0",
    "committed parent=1",
    "[VFS-C2K1] native inherited stdio payload and offset PASS",
    "[VFS-C2K1] Helios inherited stdio payload and offset PASS",
    "[VFS-C2K1] mixed file, TTY, pipe and socket I/O PASS",
    "[BOOT-IO] mkdir stat chdir relative file lifecycle PASS",
    "[SunlightOS] Phase 3.5 OK",
    "[BOOT-IO] enumerate stat open read seek close and write denial PASS",
    "committed parent=2",
    "[VFS-C2K2B1] native persistent file sync returned success",
    "[BOOT-IO] independent nonboot file and mount isolation PASS",
    "[VFS-N1O] released lease=",
    "[BOOT-IO] boot readback after nonboot withdrawal PASS",
    "[BOOT-IO] Helios stat openat read seek close PASS",
    "[BOOT-IO] pre-poweroff service_descriptions=0 refs=0",
    "[BOOT-IO] pre-poweroff acknowledged service closes=18",
    "[BOOT-IO] all consumer acknowledgements complete",
)
PANIC_MARKERS = ("panicked at ", "Stop code: KERNEL_PANIC")


def verify_service_loss(serial):
    if (any(marker in serial for marker in PANIC_MARKERS)
            or "[BOOT-IO] persistent kernel boot attachments=0" not in serial
            or "[BOOT-LOSS] before withdrawal descriptions=3 refs=4" not in serial
            or "[BOOT-LOSS] retiring VFS with two Native descriptions and one duplicated Helios description" not in serial
            or "[BOOT-LOSS] pathname operations rejected" not in serial
            or serial.count("[BOOT-LOSS] stale read and new open rejected") != 2
            or "[BOOT-LOSS] descriptions closed" not in serial
            or "[BOOT-LOSS] Helios stale I/O and pathname rejection, duplicate close and exit PASS" not in serial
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
        subprocess.run(["mmd", "-i", str(image), "::PROBE", "::BOOT"], check=True)
    for path, data in files.items():
        seed = work / pathlib.Path(path).name
        seed.write_bytes(data)
        subprocess.run(["mcopy", "-i", str(image), str(seed), f"::{path}"], check=True)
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
        before = (work / f"{name}.before").read_bytes()
        actual_image = image.read_bytes()
        expected_image = bytearray(before)
        if changed_path is not None:
            if before.count(old) != 1:
                raise RuntimeError(f"{name}: ambiguous seeded payload location")
            payload = before.index(old)
            expected_image[payload:payload + len(old)] = files[changed_path]
            sector_bytes = int.from_bytes(before[11:13], "little")
            cluster_sectors = before[13]
            data_sector = (int.from_bytes(before[14:16], "little")
                           + before[16] * int.from_bytes(before[36:40], "little"))
            root_cluster = int.from_bytes(before[44:48], "little")
            root = (data_sector + (root_cluster - 2) * cluster_sectors) * sector_bytes
            stem, suffix = changed_path.split(".")
            short_name = (stem.ljust(8) + suffix.ljust(3)).encode("ascii")
            entries = [entry for entry in range(root, root + sector_bytes * cluster_sectors, 32)
                       if before[entry:entry + 11] == short_name]
            if len(entries) != 1:
                raise RuntimeError(f"{name}: expected one matching FAT root entry")
            stamp = entries[0] + 22
            clock = int.from_bytes(actual_image[stamp:stamp + 2], "little")
            date = int.from_bytes(actual_image[stamp + 2:stamp + 4], "little")
            datetime(1980 + (date >> 9), (date >> 5) & 15, date & 31,
                     clock >> 11, (clock >> 5) & 63, (clock & 31) * 2)
            expected_image[stamp:stamp + 4] = actual_image[stamp:stamp + 4]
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
    parser.add_argument("--usb", action="store_true")
    parser.add_argument("--busy", action="store_true")
    parser.add_argument("--cpus", type=int, choices=(1, 2, 4), default=1)
    parser.add_argument("--uefi", nargs=2, type=pathlib.Path, metavar=("CODE", "VARS"),
                        help="OVMF code image and variable store template")
    parser.add_argument("--stdio-only", action="store_true")
    parser.add_argument("--shared-namespace", action="store_true")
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
    boot_files = {"HELLO.TXT": b"SunlightOS FAT32 boot volume\n",
                  "BOOT/PHASE35.TXT": b"Phase 3.5 FAT32 OK\n",
                  "PROBE/DATA.TXT": BOOT_PAYLOAD, "PROBE/WRITE.TXT": boot_seed}
    other_files = {"OTHER.TXT": other_seed}
    if args.shared_namespace:
        for name, flags in (("NATIVE.ELF", []), ("HELIOS.ELF", ["-DHELIOS"])):
            elf = work / name
            subprocess.run(["cc", "-Wall", "-Wextra", "-Werror", "-Os", "-nostdlib",
                            "-static", "-no-pie", "-fno-stack-protector",
                            "-Wl,--build-id=none", *flags,
                            "tools/tests/vfs-shared-namespace.c", "-o", elf], check=True)
            if flags:
                subprocess.run(["bash", "tools/stamp_helios_elf.sh", elf], check=True)
            boot_files[name] = elf.read_bytes()
    drives = []
    for slot, (name, files) in enumerate((("boot", boot_files), ("other", other_files)), 10):
        image = prepare(work, name, files)
        drives += ["-drive", f"file={image},format=raw,if=none,id={name},cache=writeback"]
        if name == "other" and args.usb:
            drives += ["-device", "qemu-xhci,id=storage,addr=0x0b,p2=1,p3=0",
                       "-device", "usb-storage,bus=storage.0,port=1,drive=other,removable=on"]
        else:
            drives += ["-device", f"virtio-blk-pci,drive={name},disable-modern=on,addr={slot:#x}"]
    with (work / "qemu.log").open("wb") as log:
        command = [
            "qemu-system-x86_64", "-m", "2048M", "-smp", str(args.cpus), "-cpu", "max",
            "-display", "none", "-no-reboot", "-nic", "none", "-boot", "d",
            "-cdrom", str(iso), "-serial", f"file:{work / 'serial.log'}", *drives,
        ]
        if args.uefi:
            code, template = args.uefi
            variables = work / "ovmf-vars.fd"
            shutil.copyfile(template, variables)
            command += ["-drive", f"if=pflash,format=raw,readonly=on,file={code}",
                        "-drive", f"if=pflash,format=raw,file={variables}"]
        if args.fault or args.stdio_only:
            with subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT) as guest:
                try:
                    deadline = time.monotonic() + 90
                    serial_path = work / "serial.log"
                    serial = ""
                    while guest.poll() is None and time.monotonic() < deadline:
                        if serial_path.exists():
                            serial = serial_path.read_text(errors="replace")
                            if any(marker in serial for marker in (
                                ("[VFS-C2K1] stdio reference census rows=0 refs=0"
                                 if args.stdio_only else "[BOOT-FAULT] zero unresolved ownership"),
                                *PANIC_MARKERS,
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
    if f"Per-core work-stealing scheduler: {args.cpus} online core(s)" not in serial:
        raise RuntimeError(f"guest did not bring {args.cpus} CPUs online")
    if not args.usb and "[BLK]  Discovered VirtIO PCI 00:0b.0 parent=2" not in serial:
        raise RuntimeError("the ordinary VirtIO PCI scan did not install the second parent")
    if args.stdio_only:
        published = re.findall(r"\[VFS-C2K1\] published (pid=\d+ incarnation=\d+ image=\d+) streams=(\d+)", serial)
        refused = re.findall(r"\[VFS-C2K1\] refused (pid=\d+ incarnation=\d+ image=\d+)", serial)
        retired = set(re.findall(r"\[VFS-C2K1\] file owner retired (pid=\d+ incarnation=\d+ image=\d+)", serial))
        if (sorted(count for _, count in published) != ["1", "3", "3"]
                or len(refused) != 1
                or len({identity for identity, _ in published} | set(refused)) != 4
                or not ({identity for identity, _ in published} | set(refused)) <= retired
                or not all(marker in serial for marker in (
                    "[VFS-C2K1] native inherited stdio payload and offset PASS",
                    "[VFS-C2K1] Helios inherited stdio payload and offset PASS",
                    "[VFS-C2K1] mixed file, TTY, pipe and socket I/O PASS",
                    "[VFS-C2K1] pipe-gated child wrote after parent closure PASS",
                    "[VFS-C2K1] stdio reference census rows=0 refs=0",
                ))):
            raise RuntimeError("missing stdio payload, publication, compensation or retirement evidence")
        print("PASS: native and Helios stdio, pipe gate, refused publication and exact owner retirement")
        return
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
        f"[VFS-SHUTDOWN] before descriptions={int(args.busy)} refs={int(args.busy)}",
        *(("[VFS-SHUTDOWN] rejected descriptions=1 refs=1",
           "[BOOT-IO] busy shutdown rejected; description closed") if args.busy else ()),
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
    markers = tuple(
        {"committed parent=1": "committed parent=2",
         "committed parent=2": "committed parent=1"}.get(marker, marker) if args.usb else marker
        for marker in MARKERS
    )
    for marker in markers + shutdown_markers:
        found = serial.find(marker, position)
        if found < 0:
            raise RuntimeError(f"missing ordered serial marker: {marker}")
        position = found + len(marker)

    if serial.index("[ACPI] Shutdown:") < serial.index(shutdown_markers[-2]):
        raise RuntimeError("ACPI S5 preceded confirmed settlement")
    for parent in (1, 2):
        mappings = "None" if args.usb and parent == 1 else "Some(0)"
        expected = (
            f"[VFS-SHUTDOWN] pre-S5 parent={parent} status=Vacant committed=None "
            f"active_lease=false pending_blocks=0 transport_pending=false mapping_users={mappings} "
            "flush_pending=false retained_data=0 unresolved=false retained_dma=20480 reclaimed_dma=0"
        )
        if expected not in serial:
            raise RuntimeError(f"parent {parent}: missing settled inventory")
        if f"[VFS-SHUTDOWN] before parent={parent} status=Active committed=Some(" not in serial:
            raise RuntimeError(f"parent {parent}: missing committed attachment at start")
        if args.busy:
            before, rejected = (
                re.search(rf"^\[VFS-SHUTDOWN\] {boundary} parent={parent} (.*)$", serial, re.M)
                for boundary in ("before", "rejected")
            )
            if rejected is None or before is None or before[1] != rejected[1]:
                raise RuntimeError(f"parent {parent}: ownership changed on rejected shutdown")
    before_poweroff = serial.split("[VFS-SHUTDOWN] before descriptions=", 1)[0]
    sync_return = before_poweroff.find("[VFS-C2K2B1] native persistent file sync returned success")
    sync_reply = re.search(
        r"\[VFS-C2K2B1\] authenticated service sync reply request=\d+ epoch=\d+ errno=0\b",
        before_poweroff,
    )
    if sync_reply is None or sync_return < sync_reply.end():
        raise RuntimeError("missing authenticated service completion before native sync returned")
    if args.busy:
        before_poweroff = before_poweroff.split("[FSTAB] boot apply complete", 1)[1]
    ordinary_marker = "[VFS-C2K3] ordinary Native applets shared retained cwd PASS"
    if args.shared_namespace:
        ordinary_marker = "[VFS-C2K3A] Native and Helios shared namespace PASS"
        staging = "[VFS-C2K3A] staged mutable executable sources"
        shared_serial = serial.split("[VFS-SHUTDOWN] before descriptions=", 1)[0]
        workload = shared_serial.split(staging, 1)[-1].split(ordinary_marker, 1)[0]
        opened = re.findall(r"installed service description pid=(\d+) linux=(true|false) fd=\d+ epoch=(\d+)", workload)
        owners = {pid for pid, _, _ in opened}
        mapped = re.findall(r"\[VFS-D2A\] committed pid=(\d+) .*span=4096 bytes=6 ", workload)
        expected_mappers = {pid for pid, linux, _ in opened if linux == "true"}
        native_opens = Counter(pid for pid, linux, _ in opened if linux == "false")
        exec_owners = {pid for pid, count in native_opens.items() if count == 4}
        expected_mappers.update(exec_owners)
        if len(mapped) != 2 or set(mapped) != expected_mappers:
            raise RuntimeError("missing Native or Helios private file mapping")
        closed = re.findall(r"service close acknowledged pid=(\d+) epoch=(\d+) errno=0\b", workload)
        retirements = re.findall(r"file owner retired pid=(\d+) incarnation=(\d+) image=(\d+)", workload)
        retired = {pid for pid, _, _ in retirements}
        exec_retirements = [(pid, incarnation, image) for pid, incarnation, image in retirements
                            if pid in exec_owners]
        exits = set(re.findall(r"process_mark_finished pid=(\d+) name='c2k3a-(?:native|linux)' reason=exit code=0\b", workload))
        if (ordinary_marker not in shared_serial or staging not in shared_serial
                or "[VFS-C2K1] stdio reference census rows=0 refs=0" not in workload
                or Counter(linux for _, linux, _ in opened) != {"true": 7, "false": 5}
                or workload.count("[SYSCALL] exec: service descriptors surviving=1 transferred=1") != 1
                or len(exec_retirements) != 2
                or len({(pid, incarnation) for pid, incarnation, _ in exec_retirements}) != 1
                or len({image for _, _, image in exec_retirements}) != 2
                or len(owners) != 3 or owners != exits or not owners <= retired
                or not Counter((pid, epoch) for pid, epoch in closed if pid in owners)
                    <= Counter((pid, epoch) for pid, _, epoch in opened)
                or len([pid for pid, _ in closed if pid not in owners]) != 3):
            raise RuntimeError("missing shared namespace service ownership or settlement")
    if ordinary_marker in before_poweroff:
        before_poweroff = before_poweroff.split(ordinary_marker, 1)[1]
    before_poweroff = before_poweroff.split("[BOOT-IO] all consumer acknowledgements complete", 1)[0]
    installed = re.findall(r"installed service description pid=(\d+) linux=(true|false) fd=\d+ epoch=(\d+)",
                           before_poweroff)
    closed = re.findall(r"service close acknowledged pid=(\d+) epoch=(\d+) errno=0\b",
                        before_poweroff)
    if (len(installed) != 18 or sum(linux == "true" for _, linux, _ in installed) != 1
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
