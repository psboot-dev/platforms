#!/bin/bash
# bootc installs <image> (arm64) to an ext4 disk; psboot in unkernel boots
# its default entry (login.mjs). Run on an arm64 host, after `npm ci`, with
# psboot's source in web/psboot.
# Usage: sudo web/bootc.sh <image> <ostree|composefs> <psboot> <minutes>
set -euo pipefail
PSBOOT=$(realpath "$3")
W=$(mktemp -d)
trap 'rm -rf "$W"' EXIT
cd "$(dirname "$0")"
bash psboot/tests/bootc-install.sh "$1" "$2" "$W/disk.img" console=hvc0
du -h --apparent-size "$W/disk.img"; du -h "$W/disk.img"
node login.mjs "$PSBOOT" "$W/disk.img" "$4" login
