from pathlib import Path
import subprocess
import sys

from accounting import check
from test_vfs_integrated_guest import run
from vfs_enomem_attribution import CASES, IsolatedGrowth

root = Path("target/vfs-c2k8c5")
fixtures = Path(__file__).parent
cpus, case, attempt = sys.argv[1:4]
order = CASES[case]
flags = ("-Wall", "-Wextra", "-Werror", "-O2", "-nostdlib", "-static",
         "-no-pie", "-fno-stack-protector", "-Wl,--build-id=none")
extra = ("peak.elf", "settle.elf", "launch.elf", "cn.elf", "ch.elf")
work = root / f"{cpus}-{case}-{attempt}"

class Matched(IsolatedGrowth):
    def seed(self, work, image, setup):
        super().seed(work, image, setup)
        source = fixtures / "concurrent.c"
        # Distinct auxiliary names separate the concurrent and matched programs.
        concurrent = work / "concurrent.c"
        concurrent.write_text(source.read_text().replace("/mnt/native.elf", "/mnt/cn.elf")
                              .replace("/mnt/helios.elf", "/mnt/ch.elf"))
        peak_flags = (f"-D{order[0].upper()}_ONLY",) if len(order) == 1 else ()
        for out, src, options in (
            ("peak.elf", fixtures / "verify-peak.c", peak_flags),
            ("settle.elf", fixtures / "settle.c", ()),
            ("launch.elf", concurrent, ("-DLAUNCHER",)),
            ("cn.elf", concurrent, ()),
            ("ch.elf", concurrent, ("-DHELIOS",)),
        ):
            binary = work / out
            setup("cc", *flags, *options, str(src), "-o", str(binary))
            if out == "ch.elf":
                setup("bash", "tools/stamp_helios_elf.sh", str(binary))
            setup("mcopy", "-i", str(image), str(binary), f"::{out}")
        script = work / "measure.sh"
        lines = ["mkdir /state/users/0 || exit 11", "/mnt/settle.elf || exit 12"]
        lines.extend(f"/mnt/{name}.elf > /state/users/0/{name}.csv || exit 13"
                     for name in order)
        lines.extend(["/mnt/peak.elf || exit 14",
                      "rm " + " ".join(f"/tmp/{name}.dat" for name in order) + " || exit 15",
                      "/mnt/settle.elf || exit 16", "/mnt/launch.elf || exit 17"])
        script.write_text("\n".join(lines) + "\n")
        setup("mcopy", "-o", "-i", str(image), str(script), "::measure.sh")

    def session(self, work, read, guest, started, login_started, command):
        def run_command(value, **options):
            if value == "/bin/sh /mnt/measure.sh":
                options["timeout"] = 900
            return command(value, **options)

        super().session(work, read, guest, started, login_started, run_command)
        serial = read()
        assert "[C2K8C5] acquired verifier and read all live files at peak" in serial
        assert serial.count("[C2K8C5] concurrent cycle passed") == 2
        assert serial.count("[C2K8C5] native readback truncate retained unlink and close passed") == 2
        assert serial.count("[C2K8C5] helios readback truncate retained unlink and close passed") == 2

run(root / "diagnostic.elf", work, int(cpus), False, login_shutdown_only=True,
    supported_state=True, measurements=Matched(order))
for name in (*extra, *(f"{n}.elf" for n in order), "measure.sh"):
    assert subprocess.check_output(["mtype", "-i", str(work / "aux.raw"), f"::{name}"]) == (work / name).read_bytes()
for name in order:
    raw = subprocess.check_output(["mtype", "-i", str(work / "state.raw"), f"::users/0/{name}.csv"])
    (work / f"{name}.csv").write_bytes(raw)
    expected = [(op, batch, pages, pages*4096)
                for batch, pages in enumerate((256, 512, 1024, 2048, 4096))
                for op in (12, 15, 13)] + [(14, 0, 4096, 16*1024*1024)]
    rows = [tuple(map(int, row.split(","))) for row in raw.decode().splitlines()]
    assert all(len(row)==6 and row[5]==0 for row in rows)
    assert [row[:4] for row in rows] == expected
check(work, case)
print(f"Verified case {case} at {cpus} vCPUs against closed FAT images", flush=True)
