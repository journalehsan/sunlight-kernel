"""Disk preparation and closed-image verification for the isolated C2B runner."""
import hashlib
import json
import re
import shutil
import subprocess


def make_second_disk(work, first, prefix, fsinfo):
    volume = work / "parent-b-initial.fat"
    shutil.copyfile(first, volume)
    # Patch both FAT32 boot records with a distinct volume serial.
    with volume.open("r+b") as fat:
        boot = fat.read(512)
        info = int.from_bytes(boot[48:50], "little")
        backup = int.from_bytes(boot[50:52], "little")
        for sector in (0, backup):
            fat.seek(sector * 512 + 67)
            fat.write((int.from_bytes(boot[67:71], "little") ^ 1).to_bytes(4, "little"))
    seed = work / "KEEP-B.TXT"
    seed.write_bytes(b"seed-parent-B")
    subprocess.run(["mcopy", "-i", str(volume), str(seed), "::KEEP.TXT"], check=True)
    with volume.open("r+b") as fat:
        fat.seek(info * 512 + 488)
        hints = fat.read(8) if fsinfo == "populated" else b"\xff" * 8
        for sector in (info, backup + info):
            fat.seek(sector * 512)
            assert fat.read(4) == b"RRaA"
            fat.seek(sector * 512 + 488)
            fat.write(hints)
    with (work / "parent-b.raw").open("wb") as disk, volume.open("rb") as fat:
        disk.write(prefix)
        shutil.copyfileobj(fat, disk)


def install_gpt(image, volume, uuid):
    with image.open("wb") as disk:
        disk.truncate((2048 + 129024 + 34) * 512)
    subprocess.run(
        ["sfdisk", "--wipe", "never", str(image)],
        input=f"label: gpt\nstart=2048, size=129024, type=U, uuid={uuid}\n",
        text=True, check=True, stdout=subprocess.DEVNULL,
    )
    with image.open("r+b") as disk, volume.open("rb") as fat:
        disk.write(b"VFS-N1O-DISPOSABLE-ONLY!")
        disk.seek(2048 * 512)
        shutil.copyfileobj(fat, disk)
    with image.open("rb") as disk:
        prefix = disk.read(2048 * 512)
        disk.seek(129024 * 512, 1)
        return prefix, disk.read()


def configure_gpt(work):
    """Rewrap the two initialized FAT extents in distinct, redundant GPTs."""
    fstab = work.parents[1] / "sunlight-fs/etc/fstab.vfs-c2j1b"
    entries = [line.split() for line in fstab.read_text().splitlines() if line.startswith("PARTUUID=")]
    return {
        label: install_gpt(work / raw, work / volume, source.removeprefix("PARTUUID="))
        for label, raw, volume, (source, _, _, _) in zip(
            "AB", ("disposable.raw", "parent-b.raw"), ("initial.fat", "parent-b-initial.fat"),
            entries, strict=True,
        )
    }


def configure_implicit(layout, disk, volume):
    if layout == "gpt":
        install_gpt(disk, volume, "6b2415af-29be-4cc1-82f1-1429296fb033")
    elif layout == "raw":
        shutil.copyfile(volume, disk)
        with disk.open("r+b") as image:
            boot = image.read(512)
            backup = int.from_bytes(boot[50:52], "little")
            for sector in (0, backup):
                image.seek(512 * sector + 400)
                image.write(b"VFS-N1O-DISPOSABLE-ONLY!")
    elif layout == "invalid-mbr":
        # Leave the registered FAT partition type intact and invalidate its BPB.
        with disk.open("r+b") as image:
            image.seek(2048 * 512 + 11)
            image.write(b"\0\0")
    with disk.open("rb") as image:
        return hashlib.file_digest(image, "sha256").digest()


def verify_implicit(work, layout, disk, digest, boot_digest, *, usb=False):
    output = (work / "serial.log").read_text(errors="replace")
    assert "[VFS] FAT volume mounted at /boot" in output
    assert "[VFS] FAT volume mounted at /mnt" not in output
    assert "reservation refused: boot-device or I/O BAR conflict" in output
    for path, expected in ((disk, digest), (work / "boot.raw", boot_digest)):
        with path.open("rb") as image:
            assert hashlib.file_digest(image, "sha256").digest() == expected
    transport = "USB" if usb else "VirtIO"
    parent = 1 if usb else 2
    if layout == "invalid-mbr":
        assert f"[FSTAB] optional automatic {transport} failed runtime={parent + 1} /mnt" in output
        assert f"acquired parent={parent} source={parent + 1}" in output
        settled = f"settled parent={parent} lease=1" if usb else "settled lease=1"
        assert f"{settled} pending=0 mapping_users=0" in output
        assert "released lease=1" in output
        assert "committed parent=" not in output
    else:
        source, start = (parent, 0) if layout == "raw" else (parent + 1, 2048)
        mounted = output.index(f"[FSTAB] automatic {transport} mounted runtime={source} /mnt")
        acquired = output.index(f"acquired parent={parent} source={source} start={start} blocks=129024")
        committed = output.index(f"committed parent={parent}")
        assert acquired < committed < mounted
        if usb:
            check_closed_seed(work, disk, start, b"untouched")
    assert "[FSTAB] boot apply complete" in output
    print(f"PASS: implicit {transport} /mnt producer ({layout})")


def check_closed_seed(work, path, start, expected):
    with path.open("rb") as image:
        image.seek(start * 512)
        closed = work / "verified-closed.fat"
        closed.write_bytes(image.read(129024 * 512))
    with (work / "verified-fsck.log").open("wb") as log:
        subprocess.run(["fsck.fat", "-n", str(closed)], stdout=log, stderr=subprocess.STDOUT, check=True)
    assert subprocess.check_output(["mtype", "-i", str(closed), "::KEEP.TXT"]) == expected


def verify_malformed_pair(work, bad, malformed_digest, boot_digest):
    output = (work / "serial.log").read_text(errors="replace")
    healthy = "b" if bad == "a" else "a"
    parents = {"a": 1, "b": 4}
    assert f"acquired parent={parents[bad]} " in output
    assert f"committed parent={parents[bad]} " not in output
    assert "[FSTAB] REQUIRED FAILURE PARTUUID=" in output
    assert f"/mnt/parent-{bad} errno=" in output
    lease = 1 if bad == "a" else 2
    assert f"released lease={lease}" in output
    assert f"committed parent={parents[healthy]} " in output
    assert re.search(rf"\[FSTAB\] mounted PARTUUID=\S+ /mnt/parent-{healthy} runtime=", output)
    assert "[TTY]  TTY server started" in output
    assert "[FSTAB] REQUIRED FAILURE: boot degraded" in output
    paths = {"a": work / "disposable.raw", "b": work / "parent-b.raw"}
    for path, expected in ((paths[bad], malformed_digest), (work / "boot.raw", boot_digest)):
        with path.open("rb") as image:
            assert hashlib.file_digest(image, "sha256").digest() == expected
    check_closed_seed(work, paths[healthy], 2048, f"seed-parent-{healthy.upper()}".encode())
    print(f"PASS: malformed parent {bad.upper()} compensated, parent {healthy.upper()} committed")


def verify(work, prefix, boot_digest, automatic=None, usb_prefix=None, on_demand=False):
    output = (work / "serial.log").read_text(errors="replace")
    devices = re.findall(
        r"\[VFS-C2J1A\] retained parent=(\d+) queue=(\S+) bounce=(\S+) bytes=(\d+) bindings=(\d+) aggregate_bytes=(\d+)",
        output,
    )
    if usb_prefix is not None:
        usb, = re.findall(
            r"\[VFS-C2J2[AC]\].*PCI 00:0b.0 lun=0 parent=(\d+) source=(\d+) incarnation=(\S+) dma=(\S+) bytes=(\d+)(?: transport_bytes=(\d+))?",
            output,
        )
        parent, usb_source, incarnation, dma, size, transport_size = usb
        virtio, = devices
        devices.insert(0, (parent, dma, hex(int(dma, 16) + 0x4000), size, "1", size))
        total_retained = int(size) + int(virtio[3])
        assert int(virtio[3]) == int(virtio[5])
        assert ("[VFS-C2J1B] two automatic publications observed" in output) == bool(automatic)
    else:
        assert [int(entry[4]) for entry in devices] == [1, 2]
        total_retained = int(devices[-1][5])
        assert sum(int(entry[3]) for entry in devices) == total_retained
    assert len(devices) == 2
    assert len({entry[0] for entry in devices}) == 2
    assert len({address for entry in devices for address in entry[1:3]}) == 4
    assert output.count("[FAT]  FAT32 detected") == 1
    assert "[VFS] FAT volume mounted at /boot" in output
    assert f"[VFS-C2B] legacy mount fenced rows=4 boot_parent={3 if usb_prefix is not None else 1}" in output
    if on_demand:
        installed = re.findall(
            r"\[VFS-C2J2C\] (?:installed unreserved parent=(\d+) source=(\d+)|USB installed unreserved.*parent=(\d+) source=(\d+))",
            output,
        )
        assert len(installed) >= 2, installed
        ondemand = re.findall(
            r"\[VFS-C2J2C\] on-demand parent=(\d+) source=(\d+) lease=(\d+)",
            output,
        )
        assert len(ondemand) >= 2, ondemand
        for parent, source, lease in ondemand[:2]:
            marker = f"[VFS-C2J2C] on-demand parent={parent} source={source} lease={lease}"
            acquired = (
                f"acquired parent={parent} source={source} start=2048 blocks=129024 lease={lease}"
            )
            assert output.index(marker) < output.index(acquired)
        assert "[VFS-C2I1] reserved parent=" not in output
    if automatic:
        observed = output.index("[VFS-C2J1B] two automatic publications observed")
        for label, suffix, parent, lease in (("a", "1", int(devices[0][0]), 1), ("b", "2", int(devices[1][0]), 2)):
            mounted = f"[FSTAB] mounted PARTUUID=6b2415af-29be-4cc1-82f1-1429296fb03{suffix} /mnt/parent-{label}"
            commit = output.index(f"committed parent={parent} lease={lease}\n")
            assert commit < output.index(mounted)
            assert commit < observed
        assert output.index("[TTY]  TTY server started") < output.index("[FSTAB] boot apply complete")
        assert "reservation refused: boot-device or I/O BAR conflict" in output
    with (work / "boot.raw").open("rb") as image:
        assert hashlib.file_digest(image, "sha256").digest() == boot_digest

    pci = re.findall(r"PCI (00:0[bc]\.0)(?: lun=0)? parent=(\d+)", output)
    assert [address for address, _ in pci] == ["00:0b.0", "00:0c.0"]
    assert [parent for _, parent in pci] == [row[0] for row in devices]
    registry, = re.findall(r"registry \[\((\d+, \d+)\), \((\d+, \d+)\)\]", output)
    parents = [tuple(entry.split(", ")) for entry in registry]
    assert [parent for parent, _ in parents] == [entry[0] for entry in devices]
    assert parents[0][1] != parents[1][1]

    acquisitions = re.findall(
        r"acquired parent=(\d+) source=(\d+) start=2048 blocks=129024 lease=(\d+) epoch=(\d+)", output,
    )
    assert [(parent, source) for parent, source, _, _ in acquisitions] == parents * 3
    assert [int(lease) for _, _, lease, _ in acquisitions] == list(range(1, 7))
    assert len({epoch for _, _, _, epoch in acquisitions}) == 1
    assert re.findall(r"committed parent=(\d+) lease=(\d+)", output) == [
        (parent, lease) for parent, _, lease, _ in acquisitions
    ]
    assert "foreign caller rejected for live leases 1 and 2" in output
    for parent, _, lease, _ in acquisitions:
        assert f"extent boundary reads and writes rejected lease={lease}" in output
        assert f"substituted lease and stale epoch rejected lease={lease}" in output
        if int(lease) > 4:
            assert f"retiring parent={parent} lease={lease} reservations=0 attachments=1" in output
            if usb_prefix is not None and parent == usb[0]:
                assert f"[VFS-C2J2A] retired parent={parent} pending=0 mapping_users=0 retained_dma={usb[4]}" in output
            else:
                assert (
                    f"retired parent={parent} preparations=0 leases=0 attachments=0 commands=0 "
                    "mapping_users=0 retained_data=0 flush_pending=0"
                ) in output
    assert re.findall(r"released lease=(\d+)", output) == ["1", "2", "3", "4"]

    for lease, phase in [(1, 1), (2, 3), (3, 5), (4, 5)]:
        label = "ab"[(lease - 1) % 2]
        next_lease = lease + 2
        parent, source = parents[(lease - 1) % 2]
        _, queue, bounce, retained, _, _ = devices[(lease - 1) % 2]
        markers = [
            f"synchronized lease={lease}",
            (f"[VFS-C2J2A] settled parent={parent} lease={lease} pending=0 mapping_users=0 retained_dma={retained}"
             if usb_prefix is not None and parent == usb[0] else
             f"settled lease={lease} pending=0 mapping_users=0 queue={queue} bounce={bounce} retained_bytes={retained}"),
            f"released lease={lease}",
            f"stale lease rejected lease={lease}",
            f"linux phase={phase} absent=parent-{label} statfs=-2",
            f"acquired parent={parent} source={source} start=2048 blocks=129024 lease={next_lease}",
        ]
        positions = [output.index(marker) for marker in markers]
        assert positions == sorted(set(positions))

    inventories = re.findall(r"\[VFS-C2J1A-NATIVE\] inventory \[(\d+), (\d+)\]", output)
    assert len(inventories) == 7
    rows = re.findall(
        r"linux phase=(\d+) (\d+) \d+ 240:(\d+) / /mnt/parent-([ab]) rw - vfat helios-block:(\d+) rw statfs=\[19780, 512, 127006, (\d+), \6\]",
        output,
    )
    assert len(rows) == 10
    expected_phases = {(phase, label) for phase in range(7)
                       for label in "ab" if inventories[phase]["ab".index(label)] != "0"}
    assert {(int(phase), label) for phase, _, _, label, _, _ in rows} == expected_phases
    for phase, mount, dev, label, source, free in rows:
        survivor_written = int(phase) >= (4 if label == "a" else 2)
        assert int(free) == 127003 - survivor_written
        index = "ab".index(label)
        assert inventories[int(phase)][index] == mount
        assert dev == source == parents[index][1]
    retirement = re.findall(
        r"exact service image retired lease=vacant pending=0 mapping_users=0 queue=(\S+) bounce=(\S+) retained_bytes=(\d+)",
        output,
    )
    assert sorted(retirement) == sorted(entry[1:4] for entry in devices[int(usb_prefix is not None):])
    assert "shutdown fenced_parents=2 active_leases=0" in output
    assert "shutdown global service_description_rows=0 refs=0" in output

    results = {
        "transport": [
            {"pci": address, "parent": int(parent), "source": int(source),
             "queue": queue, "bounce": bounce, "retained_dma_bytes": int(size),
             "leases": [int(lease) for owner, _, lease, _ in acquisitions if owner == parent]}
            for ((address, _), (parent, source), (_, queue, bounce, size, _, _))
            in zip(pci, parents, devices)
        ],
        "retained_dma_bytes": total_retained,
        "mount_ids": inventories,
        "boot_sha256": boot_digest.hex(),
        "images": {},
    }
    if usb_prefix is not None:
        assert results["transport"][0]["source"] == int(usb_source)
        results["transport"][0].update({
            "backend": "USB BOT", "lun": 0, "transport_incarnation": incarnation,
            "transport_object_bytes": int(transport_size) if transport_size else None,
        })
        results["transport"][1]["backend"] = "VirtIO"
    for label, raw, initial in (("A", "disposable.raw", "initial.fat"),
                                ("B", "parent-b.raw", "parent-b-initial.fat")):
        disk = work / raw
        expected_prefix, expected_suffix = automatic[label] if automatic else (prefix, b"")
        if usb_prefix is not None and label == "A" and not automatic:
            expected_prefix = usb_prefix
        with disk.open("rb") as image:
            assert image.read(len(expected_prefix)) == expected_prefix
            after = image.read(129024 * 512)
            assert image.read() == expected_suffix
        closed = work / f"parent-{label.lower()}-closed.fat"
        closed.write_bytes(after)
        for phase, path in (("initial", work / initial), ("closed", closed)):
            with (work / f"parent-{label.lower()}-{phase}-fsck.log").open("wb") as log:
                subprocess.run(["fsck.fat", "-n", str(path)], stdout=log, stderr=subprocess.STDOUT, check=True)
        listing = subprocess.check_output(["mdir", "-b", "-i", str(closed), "::"])
        assert set(listing.splitlines()) == {
            b"::/KEEP.TXT", f"::/{label}.TXT".encode(), f"::/{label}LIVE.TXT".encode(),
        }, listing
        for name, data in {
            "KEEP.TXT": f"seed-parent-{label}",
            f"{label}.TXT": f"physical-parent-{label}",
            f"{label}LIVE.TXT": f"physical-parent-{label}",
        }.items():
            assert subprocess.check_output(["mtype", "-i", str(closed), f"::{name}"]) == data.encode()
        other = "B" if label == "A" else "A"
        for foreign in (f"physical-parent-{other}", f"seed-parent-{other}"):
            assert foreign.encode() not in after
        before = (work / initial).read_bytes()
        assert len(before) == len(after)
        reserved = int.from_bytes(before[14:16], "little")
        fat_size = int.from_bytes(before[36:40], "little")
        root = reserved + 2 * fat_size
        info = int.from_bytes(before[48:50], "little")
        backup = int.from_bytes(before[50:52], "little")
        changed = {pos // 512 for pos in range(0, len(before), 512)
                   if before[pos:pos + 512] != after[pos:pos + 512]}
        expected = {reserved, reserved + fat_size, root, root + 2, root + 3}
        expected.update(lba for lba in (info, backup + info)
                        if before[lba * 512 + 488:lba * 512 + 496] != b"\xff" * 8)
        assert changed == expected, (label, sorted(changed), sorted(expected))
        for lba in (info, backup + info):
            assert after[lba * 512 + 488:lba * 512 + 496] == b"\xff" * 8
        assert after[reserved * 512:(reserved + 1) * 512] == after[
            (reserved + fat_size) * 512:(reserved + fat_size + 1) * 512
        ]
        with disk.open("rb") as image:
            raw_digest = hashlib.file_digest(image, "sha256").hexdigest()
        results["images"][label] = {
            "raw": raw, "raw_sha256": raw_digest,
            "initial_fat_sha256": hashlib.sha256(before).hexdigest(),
            "closed_fat_sha256": hashlib.sha256(after).hexdigest(),
            "changed_fat_sectors": sorted(changed),
        }
    (work / "qualification.json").write_text(json.dumps(results, indent=2) + "\n")
    if on_demand and usb_prefix is None:
        print("PASS: initially-unreserved VirtIO parents, on-demand ownership and closed-image checks")
    elif on_demand:
        print("PASS: initially-unreserved USB and VirtIO parents, on-demand ownership and closed-image checks")
    elif usb_prefix is None:
        print("PASS: two physical VirtIO parents, independent withdrawal and closed-image checks")
    else:
        print("PASS: independent USB and VirtIO parents, withdrawal and closed-image checks")
