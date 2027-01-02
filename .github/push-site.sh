#!/bin/bash
# Usage: [SITE=<image>] .github/push-site.sh <directory> <ps5|ps5-rpm|asahi|pc|web>
# A platform's directory of the Pages site, as ghcr.io/<owner>/psboot-site:<platform>, signed by the workflow that runs:
# get-site.sh, by which site.yml deploys all, takes no other. For root's podman, logged in.
set -euo pipefail

site="${SITE:-ghcr.io/${GITHUB_REPOSITORY_OWNER,,}/psboot-site}:$2" d="$(mktemp -d)"
tar -C "$1" -cf "$d/site.tar" .
"$(dirname "$0")/sign.sh" "$d/site.tar"
sudo podman artifact add --replace "$site" "$d/site.tar" "$d/site.tar.sigstore.json"
sudo podman artifact push "$site"
rm -rf "$d"
