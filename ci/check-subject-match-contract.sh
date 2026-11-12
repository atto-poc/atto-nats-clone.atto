#!/usr/bin/env bash
# Source/receipt verification ONLY. Does not assert real Atto compiler execution.
set -euo pipefail
cd "$(dirname "$0")/.."
check_blob() {
  local path="$1" expected="$2"
  test "$(git hash-object "$path")" = "$expected"
  test "$(git rev-parse "HEAD:$path")" = "$expected"
}
check_blob src/core/subjects.atto 538a98c2ec79a4d859cd41ac6b85fde9f62e6869
check_blob tests/guest/subject_match_contract.atto 88bb9f1a578e8b5494df2fd9d459d54e13eb6cb4
check_blob tests/compiler/AttoNatsSubjectMatchGuestTest.java 0049e662e127bbe2ee2fe10e8c1b3dc353da2173
test "$(head -n 1 src/core/subjects.atto)" = 'use namespace core;'
test "$(head -n 1 tests/guest/subject_match_contract.atto)" = 'use namespace guest;'
# Exactly two splits within this hot matcher (the exported validators still
# independently tokenize their own external calls).
matcher="$(sed -n '/^pub fnc subject_matches(/,/^}/p' src/core/subjects.atto)"
test "$(printf '%s\n' "$matcher" | grep -Fc 'split_literal(".")')" -eq 2
grep -Fq 'OresCompiler.parseAndTypeCheck(joined)' tests/compiler/AttoNatsSubjectMatchGuestTest.java
grep -Fq 'ctx.eval(Source.newBuilder(' tests/compiler/AttoNatsSubjectMatchGuestTest.java
echo "ATTO_SUBJECT_MATCH_SOURCE_BLOB=538a98c2ec79a4d859cd41ac6b85fde9f62e6869"
echo "ATTO_SUBJECT_MATCH_GUEST_BLOB=88bb9f1a578e8b5494df2fd9d459d54e13eb6cb4"
echo "ATTO_SUBJECT_MATCH_SPLIT_CALL_SITES=2"
echo "ATTO_COMPILER_EXECUTED=false"
echo "ATTO_GUEST_EXECUTED=false"
echo "ATTO_PERFORMANCE_SPEEDUP_MEASURED=false"
