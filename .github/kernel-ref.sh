#!/bin/bash
# Usage: [OGC=1] .github/kernel-ref.sh <config> <package>
# Prints, for $GITHUB_OUTPUT, ref=<the image of ps5/kernel/build.sh's kernel with <config>>, tagged by what it is compiled
# from (ps5/kernel/key.sh), and have=true when the registry has it. Only main writes :<key>, which main reuses; a pull
# request ($PR) or another branch takes main's or builds its own under a tag of its own, which one from a fork ($FORK)
# cannot push.
set -euo pipefail

key="$("$(dirname "$0")/../ps5/kernel/key.sh" "$1")"
image="ghcr.io/${GITHUB_REPOSITORY_OWNER,,}/$2"
ref="$image:$key"
# Logged in: a new package starts private. Out again at the end: what the job builds next gets no token.
trap 'skopeo logout ghcr.io >&2' EXIT
skopeo login ghcr.io -u "$GITHUB_ACTOR" --password-stdin <<<"$GITHUB_TOKEN" >&2
have() { skopeo inspect --raw "docker://$1" >/dev/null 2>&1; }
if [ "$GITHUB_EVENT_NAME" = pull_request ] || [ "$GITHUB_REF" != refs/heads/main ]; then
    if ! have "$ref"; then
        scope="pr-$PR"
        [ "$GITHUB_EVENT_NAME" = pull_request ] || scope="branch-$(tr -c 'A-Za-z0-9_.\n-' - <<<"$GITHUB_REF_NAME" | cut -c1-80)"
        ref="$image:$scope-$key"
    fi
fi
echo "ref=$ref"
if have "$ref"; then
    echo "have=true"
elif [ "$FORK" = true ]; then
    echo "::error::a pull request from a fork cannot push $ref, which the boot job takes: its kernel/ changes run from a branch of this repository" >&2
    exit 1
fi
