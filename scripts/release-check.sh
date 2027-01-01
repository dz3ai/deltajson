#!/usr/bin/env bash
# Release gate: refuse to tag/publish unless CI is green on HEAD.
#
# Usage: scripts/release-check.sh
# Exits 0 only when the latest CI run for the current HEAD is completed and
# successful. Runs locally against the GitHub API (gh CLI, authenticated).
set -euo pipefail
COMMIT=$(git rev-parse HEAD)
RUN=$(gh run list --commit "$COMMIT" --workflow ci.yml --limit 1 \
      --json databaseId,status,conclusion,name --jq '.[0]')
if [ -z "$RUN" ] || [ "$RUN" = "null" ]; then
  echo "release-check: no CI run found for $COMMIT — push first, then re-run." >&2
  exit 1
fi
STATUS=$(echo "$RUN" | python3 -c 'import json,sys; print(json.load(sys.stdin)["status"])')
CONCLUSION=$(echo "$RUN" | python3 -c 'import json,sys; print(json.load(sys.stdin)["conclusion"] or "")')
echo "release-check: HEAD=$COMMIT CI status=$STATUS conclusion=${CONCLUSION:-<pending>}"
if [ "$STATUS" != "completed" ] || [ "$CONCLUSION" != "success" ]; then
  echo "release-check: CI is not green on HEAD — refusing to release." >&2
  echo "  wait for CI: gh run watch $(echo "$RUN" | python3 -c 'import json,sys; print(json.load(sys.stdin)["databaseId"])')" >&2
  exit 1
fi
echo "release-check: CI green — tagging/publishing is allowed."
