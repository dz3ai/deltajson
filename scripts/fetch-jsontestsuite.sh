#!/usr/bin/env bash
# Fetch JSONTestSuite (nst/JSONTestSuite) and vendor the y_*/n_* fixtures.
# Uses $TMPDIR for the clone; i_* (implementation-defined) are skipped.
set -euo pipefail
TMP="${TMPDIR:-/tmp}"
rm -rf "$TMP/JSONTestSuite"
git clone --depth 1 https://github.com/nst/JSONTestSuite.git "$TMP/JSONTestSuite"
DEST="$(dirname "$0")/../tests/fixtures/jsontestsuite"
rm -rf "$DEST"
mkdir -p "$DEST"
cp "$TMP"/JSONTestSuite/test_parsing/y_* "$DEST/" 2>/dev/null || true
cp "$TMP"/JSONTestSuite/test_parsing/n_* "$DEST/" 2>/dev/null || true
echo "vendored $(ls "$DEST" | wc -l) fixtures into tests/fixtures/jsontestsuite"
