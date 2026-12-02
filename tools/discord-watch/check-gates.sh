#!/usr/bin/env bash
# The pull request check: snapshot the client as it is and fail on a gate
# or definition that finds nothing or too much, listing what those the pull
# request adds or changes find. If Discord can't be reached, say so and pass:
# that is no fault of the pull request.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cli() { node "$here/cli.mjs" "$@"; }

if ! cli fetch "$work/build" >/dev/null; then
  echo "::warning::Couldn't fetch Discord's client, so the gates weren't checked"
  exit 0
fi
cli snapshot "$work/build" --out "$work/snapshot.json"

base=()
if [[ -n ${BASE_REF:-} ]] && git -C "$repo" fetch -q --depth=1 origin "$BASE_REF" &&
  git -C "$repo" show FETCH_HEAD:tools/discord-watch/watch.json >"$work/base.json"; then
  base=(--base "$work/base.json")
fi
cli check-gates "$work/snapshot.json" "${base[@]}"
