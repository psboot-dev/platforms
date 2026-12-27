#!/bin/bash
# Usage: .github/sign.sh <file> [<installer> <reference>]
# <file>'s signature, cosign's by the workflow that runs, with no key, as <file>.sigstore.json. With <installer>,
# psboot-install or ps5-install, <file> is the SHA256SUMS of the kernel bundle <reference> (psboot's docs/contracts.md,
# "Kernel bundle"), checked as an install checks it.
set -euo pipefail

signature="$(mktemp)"
cosign sign-blob --yes --signing-config "$(dirname "$0")/signing-config.json" --bundle "$signature" "$1"
sudo install -m 0644 "$signature" "$1.sigstore.json"
rm "$signature"
[ $# = 1 ] || "$2" signed "$(dirname "$1")" "$3" "$GITHUB_SERVER_URL/$GITHUB_WORKFLOW_REF"
