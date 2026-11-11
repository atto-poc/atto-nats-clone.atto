#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
count=0
while IFS= read -r -d '' file; do
  count=$((count + 1))
  first_line="$(head -n 1 "$file")"
  if [[ ! "$first_line" =~ ^use[[:space:]]+namespace[[:space:]]+[A-Za-z_][A-Za-z0-9_.]*\;$ ]]; then
    printf "MISSING_FIRST_LINE_NAMESPACE=%s\n" "$file" >&2
    exit 1
  fi
done < <(find src tests -type f -name '*.atto' -print0)
if (( count == 0 )); then
  echo "NO_ATTO_FILES_FOUND" >&2
  exit 1
fi
echo "NAMESPACE_FILES_VERIFIED=$count"
