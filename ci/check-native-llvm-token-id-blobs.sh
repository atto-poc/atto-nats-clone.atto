#!/usr/bin/env bash
# Source identity only. Not a native compiler/guest execution receipt.
set -euo pipefail
cd "$(dirname "$0")/.."
check() {
  local file="$1" expected="$2"
  test "$(git hash-object "$file")" = "$expected"
  test "$(git rev-parse "HEAD:$file")" = "$expected"
}
check src/core/token_id_subjects.atto 3f1ab64039b072c05e04c381ddfe5d10edce689e
check tests/guest/native_llvm_pretokenized_token_ids.atto 4d8240cdec060f6b128321730aca02bb1cc687d7
test "$(head -n 1 src/core/token_id_subjects.atto)" = 'use namespace core;'
test "$(head -n 1 tests/guest/native_llvm_pretokenized_token_ids.atto)" = 'use namespace guest;'
grep -Fq 'pub fnc match_token_ids(' src/core/token_id_subjects.atto
grep -Fq 'pub fnc main(): int {' tests/guest/native_llvm_pretokenized_token_ids.atto
if grep -Fq 'fnc match_token_ids(' tests/guest/native_llvm_pretokenized_token_ids.atto; then
  echo 'DUPLICATED_MATCHER_IN_GUEST' >&2; exit 1
fi
grep -Fq 'return 42;' tests/guest/native_llvm_pretokenized_token_ids.atto
echo 'ATTO_NATS_SCALAR_APP_BLOB=3f1ab64039b072c05e04c381ddfe5d10edce689e'
echo 'ATTO_NATS_SCALAR_GUEST_BLOB=4d8240cdec060f6b128321730aca02bb1cc687d7'
echo 'ATTO_NATS_LLVM_COMPILER_EXECUTED=false'
