"""Boot a gpu-comp-test image without attaching a writable disk."""
import argparse
from pathlib import Path

from desktop_tty_ux_gate import Guest


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("iso", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--ovmf", action="store_true")
    args = parser.parse_args()
    args.out.mkdir(parents=True, exist_ok=False)
    guest = Guest(args.iso, args.out, offline=True, optical_firmware=None if args.ovmf else False,
                  q35_dvd=args.ovmf)
    try:
        guest.wait("[TTY]  Login screen ready")
        for marker in (
            "[GPU-COMP] cross-client denied, exiting in-flight PASS",
            "[GPU-COMP] lifecycle isolation cancellation cleanup PASS",
            "[GPU-COMP] supervised restart and epoch rejection PASS",
        ):
            guest.wait(marker, timeout=35)
        guest.wait("[GPU-COMP] registered ready", count=2)
        print("PASS native GPU surface lifecycle and restart")
    finally:
        guest.close()


if __name__ == "__main__":
    main()
