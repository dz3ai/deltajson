#!/usr/bin/env bash
# Sync a deltajson blog post to the dz3ai.github.io Jekyll site.
#
# Usage: scripts/sync-blog-to-site.sh <blog-post.md> <YYYY-MM-DD> "<Title>" [HH:MM]
#
# The source markdown lives in this repo under blog/ (canonical). This script
# prepends Jekyll front matter and commits the post into _posts/ of the site
# repo via the GitHub API, so the site (and its RSS feed) picks it up.
set -euo pipefail
SRC="${1:?usage: sync-blog-to-site.sh <blog-post.md> <YYYY-MM-DD> <Title> [HH:MM]}"
DATE="${2:?date YYYY-MM-DD}"
TITLE="${3:?title}"
TIME="${4:-10:00}"
SITE=dz3ai/dz3ai.github.io
SLUG=$(basename "$SRC" .md | sed -E 's/^[0-9]{4}-[0-9]{2}-[0-9]{2}-//')
POST="_posts/${DATE}-${SLUG}.md"
TMP=$(mktemp "${TMPDIR:-/tmp}/deltajson-post-XXXX.md")
{
  echo "---"
  echo "layout: post"
  printf 'title: "%s"\n' "$TITLE"
  echo "date: ${DATE} ${TIME}:00 +0800"
  echo "author: Danny Zeng"
  echo "categories: [Release]"
  echo "tags: [rust, json, llm, streaming, parser, agents]"
  echo "source_repo: deltajson"
  echo "---"
  echo
  cat "$SRC"
} > "$TMP"
gh api -X PUT "repos/$SITE/contents/$POST" --input - --jq '.content.sha' <<< "$(python3 -c 'import base64,json,sys; print(json.dumps({"message":"deltajson release post: '"$TITLE"'","content":base64.b64encode(open(sys.argv[1],"rb").read()).decode()}))' "$TMP")"
rm -f "$TMP"
echo "published: https://dz3ai.github.io/blog/${DATE//-//}/" 
