#!/bin/bash
# Usage: .github/channel.sh <psboot-install> <artifact> <commit> <channel>
# The kernel bundles <artifact>:<commit's first 12 digits>[-<variant>], as they are, in the channel latest, beta or pre
# (psboot's docs/kernel-bundle.md): <artifact>:<channel>[-<variant>], each signed as that. For the workflow that signs
# them, with podman logged in as root.
set -euo pipefail

installer="$(realpath "$1")" artifact="$2" commit="${3::12}" channel="$4"
config="$(realpath "$(dirname "$0")/signing-config.json")"
workflow="$GITHUB_SERVER_URL/$GITHUB_WORKFLOW_REF"
header='# psboot kernel bundle '

there="$(sudo skopeo list-tags --retry-times 3 "docker://$artifact" | jq -r '.Tags[]')"
tags="$(grep -E "^$commit(-|\$)" <<<"$there" || true)"
[ -n "$tags" ] || { echo "::error::there is no $artifact:$commit" && exit 1; }
for tag in $tags; do
    to="$artifact:$channel${tag#"$commit"}" d="$(mktemp -d)"
    sudo podman artifact pull -q "$artifact:$tag" >/dev/null
    sudo podman artifact extract "$artifact:$tag" "$d"
    sudo chown -R "$(id -u)" "$d"
    # Main's own: a branch's has no signature.
    was="$(sed -n "1s/^$header//p" "$d/SHA256SUMS")"
    [ "${was%:*}" = "$artifact" ] || { echo "::error::$artifact:$tag is signed as $was" && exit 1; }
    "$installer" signed "$d" "$was" "$workflow"
    sed -i "1s|.*|$header$to|" "$d/SHA256SUMS"
    rm "$d/SHA256SUMS.sigstore.json"
    cosign sign-blob --yes --signing-config "$config" --bundle "$d/SHA256SUMS.sigstore.json" "$d/SHA256SUMS"
    "$installer" signed "$d" "$to" "$workflow"
    (cd "$d" && sudo podman artifact add "$to" * >/dev/null)
    sudo podman artifact push -q "$to"
    sudo podman artifact rm "$to" "$artifact:$tag" >/dev/null
    rm -rf "$d"
    echo "$to: $tag"
done
# The variants the channel or latest has and this commit does not.
for tag in $(sed -nE "s/^(latest|$channel)(-.*)?\$/$commit\2/p" <<<"$there" | sort -u); do
    grep -qxF "$tag" <<<"$tags" ||
        echo "::warning::there is no $artifact:$tag: $artifact:$channel${tag#"$commit"} stays an older commit's, or is not there"
done
