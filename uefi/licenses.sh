#!/bin/sh
# LICENSES' lines for a uboot-shim, and the GPL's text behind them.
# Usage: uefi/licenses.sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
rev=$(cat "$here/u-boot.rev")
at=https://github.com/${GITHUB_REPOSITORY:-psboot-dev/platforms}/tree/${COMMIT:-main}/uefi
echo "U-Boot $rev, in uboot-shim: GPL-2.0-or-later; https://github.com/u-boot/u-boot/tree/$rev with u-boot.patch, configured and built by build.sh of $at"
echo "uboot-shim around it: Apache-2.0; $at"
printf '\n==> U-Boot: GPL-2.0 <==\n\n'
cat "$here/GPL-2.0.txt"
