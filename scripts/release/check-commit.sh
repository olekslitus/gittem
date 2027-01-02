#!/bin/sh
# Check that the checked-out commit may be released: it is on main, and CI passed for it there.
# Waits for a CI run that is still going, since a release's commit and tag are pushed together.
#   scripts/release/check-commit.sh [minutes to wait, default 60]
# Needs the whole history (fetch-depth: 0), `gh`, and GH_TOKEN with `actions: read`.
set -eu
minutes=${1:-60}
fail() { echo "::error::$1" >&2; exit 1; }
sha=$(git rev-parse HEAD)
git merge-base --is-ancestor "$sha" origin/main || fail "$sha isn't on main: a release is cut from there"

end=$(($(date +%s) + minutes * 60))
while :; do
  # The newest run counts: one that failed may have been run again.
  run=$(gh run list --workflow ci.yml --branch main --event push --commit "$sha" --limit 1 \
    --json status,conclusion,url --jq '.[] | "\(.status) \(.conclusion) \(.url)"') ||
    { run="" && echo "couldn't ask GitHub for CI's result" >&2; }
  case "$run" in
    "completed success "*) echo "CI passed for $sha: ${run##* }"; exit 0 ;;
    "completed "*) fail "CI didn't pass for $sha: ${run##* }" ;;
  esac
  [ "$(date +%s)" -lt "$end" ] || fail "no CI result for $sha on main within $minutes minutes${run:+: ${run##* }}"
  echo "Waiting for CI on $sha (${run:-no run yet})"
  sleep 30
done
