#!/usr/bin/env bash
# Write SunlightOS to a USB flash drive for bare-metal boot (e.g. ThinkPad T440p)

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
IMAGE="$PROJECT_ROOT/target/sunlightos.iso"
TARGET_DISK=""
CONFIRM=0
YES=0
DO_BUILD=1

usage() {
    echo "Usage:"
    echo "  ./tools/write.sh --disk /dev/sdX --i-understand-this-will-erase-data [--yes] [--no-build]"
    echo
    echo "Options:"
    echo "  --disk /dev/sdX     Target block device (whole disk, e.g. /dev/sdb)"
    echo "  --i-understand-this-will-erase-data"
    echo "                      Required safety acknowledgment"
    echo "  --yes               Skip the interactive 'YES' confirmation prompt"
    echo "  --no-build          Do not rebuild; use existing image at $IMAGE"
    echo
    echo "Example:"
    echo "  ./tools/write.sh --disk /dev/sdb --i-understand-this-will-erase-data"
    echo "  ./tools/write.sh --disk /dev/sdb --i-understand-this-will-erase-data --yes"
    echo
    echo "This will destroy all data on the target disk and make it bootable."
    exit 1
}

require_cmd() {
    command -v "$1" >/dev/null 2>&1 || {
        echo "error: required command not found: $1"
        exit 1
    }
}

parse_args() {
    while [[ $# -gt 0 ]]; do
        case "$1" in
            --disk)
                TARGET_DISK="$2"
                shift 2
                ;;
            --i-understand-this-will-erase-data)
                CONFIRM=1
                shift
                ;;
            --yes)
                YES=1
                shift
                ;;
            --no-build)
                DO_BUILD=0
                shift
                ;;
            *)
                usage
                ;;
        esac
    done

    if [[ -z "$TARGET_DISK" ]]; then
        echo "error: --disk required"
        usage
    fi

    if [[ "$CONFIRM" -ne 1 ]]; then
        echo "error: missing --i-understand-this-will-erase-data"
        exit 1
    fi
}

check_block_device() {
    if [[ ! -b "$TARGET_DISK" ]]; then
        echo "error: not a block device: $TARGET_DISK"
        exit 1
    fi

    TYPE=$(lsblk -dn -o TYPE "$TARGET_DISK")
    if [[ "$TYPE" != "disk" ]]; then
        echo "error: target must be whole disk, not partition"
        lsblk "$TARGET_DISK"
        exit 1
    fi
}

check_root_disk() {
    ROOT_SRC=$(findmnt -no SOURCE / || true)
    # Strip btrfs subvolume suffix, e.g. /dev/sda2[/@] -> /dev/sda2
    ROOT_SRC="${ROOT_SRC%%\[*}"

    if [[ -n "$ROOT_SRC" && -b "$ROOT_SRC" ]]; then
        TARGET_NAME=$(basename "$TARGET_DISK")

        # Walk the full device tree underneath root (-s = inverse/parents) so
        # LVM/LUKS/mapper/btrfs-multi roots resolve down to their physical
        # disks, not just the immediate parent (PKNAME misses those).
        while read -r dev; do
            [[ -z "$dev" ]] && continue
            if [[ "$dev" == "$TARGET_NAME" ]]; then
                echo "error: refusing to write to disk backing root: $TARGET_DISK"
                exit 1
            fi
        done < <(lsblk -rnso NAME "$ROOT_SRC" 2>/dev/null)
    fi
}

check_mounted() {
    # MOUNTPOINT (singular) exists on old and new util-linux; MOUNTPOINTS does not
    if lsblk -nr -o MOUNTPOINT "$TARGET_DISK" | grep -q .; then
        echo "error: disk appears mounted"
        lsblk "$TARGET_DISK"
        exit 1
    fi
}

print_disk_info() {
    echo
    echo "Target disk:"
    lsblk -o NAME,SIZE,MODEL,SERIAL,TRAN,FSTYPE,MOUNTPOINT "$TARGET_DISK"
    echo
}

confirm_prompt() {
    if [[ "$YES" -eq 1 ]]; then
        return
    fi

    echo "DANGER: all data on $TARGET_DISK will be erased."
    echo "Type YES to continue:"
    read -r answer

    if [[ "$answer" != "YES" ]]; then
        echo "aborted."
        exit 1
    fi
}

build_image() {
    if [[ "$DO_BUILD" -eq 0 ]]; then
        echo "Skipping build (--no-build)."
        return
    fi

    "$SCRIPT_DIR/runs.sh" --build-only --no-version-update
}

write_image() {
    # Refuse to write an image bigger than the target device (avoids a
    # half-written, unbootable USB). lsblk -b reports bytes without needing root.
    local img_size disk_size
    img_size=$(stat -c %s "$IMAGE" 2>/dev/null || echo 0)
    disk_size=$(lsblk -bdno SIZE "$TARGET_DISK" 2>/dev/null || echo 0)
    if [[ "$img_size" -gt 0 && "$disk_size" -gt 0 && "$img_size" -gt "$disk_size" ]]; then
        echo "error: image ($img_size bytes) is larger than $TARGET_DISK ($disk_size bytes)"
        exit 1
    fi

    echo
    echo "Writing image to $TARGET_DISK"
    echo "Command:"
    echo "sudo dd if=\"$IMAGE\" of=\"$TARGET_DISK\" bs=4M status=progress conv=fsync"
    echo

    sudo dd if="$IMAGE" of="$TARGET_DISK" bs=4M status=progress conv=fsync

    sync
    sudo blockdev --rereadpt "$TARGET_DISK" || true
    sudo udevadm settle || true
}

success_message() {
    echo
    echo "✅ SunlightOS written successfully to $TARGET_DISK"
    echo
    echo "Boot tips for ThinkPad T440p:"
    echo " - Enter BIOS setup with F1 during boot"
    echo " - Disable Secure Boot (Security tab)"
    echo " - Use F12 boot menu to select the USB"
    echo " - Try both UEFI and Legacy/CSM modes if it does not boot"
    echo " - If using Legacy, ensure 'UEFI/Legacy Boot' is set to Both or Legacy First"
    echo
    echo "After first boot you can remove the USB."
}

main() {
    require_cmd lsblk
    require_cmd findmnt
    require_cmd dd

    parse_args "$@"

    if [[ "$DO_BUILD" -eq 1 ]]; then
        require_cmd cargo
        require_cmd xorriso
    fi

    check_block_device
    check_root_disk
    check_mounted
    print_disk_info
    confirm_prompt

    build_image

    if [[ ! -f "$IMAGE" ]]; then
        echo "error: image not found after build: $IMAGE"
        exit 1
    fi

    write_image

    success_message
}

main "$@"
