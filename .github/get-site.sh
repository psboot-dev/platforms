#!/bin/bash
# Usage: [SITE=<image>] .github/get-site.sh <directory> <ps5|ps5-rpm|asahi|pc|web> <workflow>
# What push-site.sh pushed for a platform, into <directory>, when <workflow> signed it
# (https://github.com/<owner>/<repository>/.github/workflows/<file>@refs/heads/main). For root's podman, logged in.
set -euo pipefail

site="${SITE:-ghcr.io/${GITHUB_REPOSITORY_OWNER,,}/psboot-site}:$2" d="$(mktemp -d)"
sudo podman artifact pull -q "$site" >/dev/null
sudo podman artifact extract "$site" "$d"
sudo chown -R "$(id -u)" "$d"
cosign verify-blob --bundle "$d/site.tar.sigstore.json" --certificate-identity "$3" \
    --certificate-oidc-issuer https://token.actions.githubusercontent.com "$d/site.tar"
mkdir -p "$1"
tar -C "$1" -xf "$d/site.tar"
rm -rf "$d"
