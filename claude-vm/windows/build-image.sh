#!/usr/bin/env bash
set -euo pipefail
[[ $# == 2 && $EUID == 0 ]] || { echo "Usage: sudo bash $0 ROOTFS.tar.gz OUTPUT_DIR" >&2; exit 2; }
here=$(dirname "$(realpath "$0")")
archive=$(realpath "$1")
output=$(realpath -m "$2")
mkdir -p "$output"
stage=$(mktemp -d "$output/.build.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
bash "$here/../build-windows-squashfs.sh" "$archive" "$stage/system.squashfs"
bash "$here/../probe-wsl-bootstrap.sh" "$stage/bootstrap.tar.gz"
install -m 644 "$here/boot.sh" "$stage/boot.sh"
image_id=$(sha256sum "$stage/system.squashfs" | cut -d ' ' -f1)
bootstrap_id=$(sha256sum "$stage/bootstrap.tar.gz" | cut -d ' ' -f1)
# Update these data versions only when the on-disk user data format changes.
printf '{"image_id":"%s","bootstrap_id":"%s","desktop_profile":1,"data_format":1,"readable_data_formats":[1]}\n' "$image_id" "$bootstrap_id" > "$stage/image.json"
for file in system.squashfs bootstrap.tar.gz boot.sh image.json; do mv -f -- "$stage/$file" "$output/$file"; done
