#!/usr/bin/env bash
set -euo pipefail
: "${ATTO_COMPILER:?must set ATTO_COMPILER to an exact-source real compiler binary}"
: "${ATTO_COMPILER_SHA:?must supply compiler's verified source commit SHA}"
if [[ ! "$ATTO_COMPILER_SHA" =~ ^[0-9a-f]{40}$ ]]; then
  echo "invalid compiler head: $ATTO_COMPILER_SHA" >&2
  exit 2
fi
echo "SCOPE=ATTO_COMPILER_EXECUTION"
echo "COMPILER_SOURCE_SHA=$ATTO_COMPILER_SHA"
echo "APPLICATION_SOURCE_SHA=$(git rev-parse HEAD)"
"$ATTO_COMPILER" src/main.atto
echo "WARNING: compiler exit alone is NOT guest execution evidence"
