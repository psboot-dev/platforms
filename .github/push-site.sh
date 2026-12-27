#!/bin/bash
# Usage: .github/push-site.sh <directory> <ps5|asahi>
# A platform's directory of the Pages site, as ghcr.io/<owner>/psboot-site:<platform>, from where site.yml deploys all.
set -euo pipefail

site="ghcr.io/${GITHUB_REPOSITORY_OWNER,,}/psboot-site:$2"
tar -C "$1" -cf "$RUNNER_TEMP/site.tar" .
sudo podman artifact add "$site" "$RUNNER_TEMP/site.tar"
sudo podman artifact push "$site"
