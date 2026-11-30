#!/usr/bin/env bash
# Package an already assembled Linux ELF in a Sunlight benchmark boot image.
set -euo pipefail

if [[ $# -ne 2 || ! -f "$1" ]]; then
    echo "usage: $0 STAMPED_COMPATBENCH_ELF OUTPUT_ISO" >&2
    exit 2
fi
export SUNLIGHT_COMPATBENCH_ELF
SUNLIGHT_COMPATBENCH_ELF=$(realpath "$1")
output=$(realpath -m "$2")
cd "$(dirname "$0")/../.."

service_flags="-C link-arg=-Tservices/user-space.ld -C relocation-model=static -C target-cpu=x86-64-v2 -C no-redzone"
RUSTFLAGS="$service_flags" cargo build --locked --package sunlight-vfs-server --release \
    --features sunlight-fs/compatbench
SUNLIGHT_TRUST_LEGACY_STATE=1 cargo build --locked --release --package sunlight-kernel --features sunlight-fs/compatbench,native_document_viewer
tools/make_hybrid_iso.sh target/x86_64-unknown-none/release/sunlight-kernel "$output"
