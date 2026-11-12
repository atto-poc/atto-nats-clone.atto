#!/usr/bin/env bash
# Exact immutable Atto guest source pin; SOURCE-ONLY, not LLVM evidence.
set -euo pipefail
cd "$(dirname "$0")/.."
guest=tests/guest/native_llvm_pretokenized_token_ids.atto
expected=98c2a04516e0fad340ada166d05d68ee8962856d
test "$(git hash-object "$guest")" = "$expected"
test "$(git rev-parse "HEAD:$guest")" = "$expected"
test "$(head -n 1 "$guest")" = 'use namespace guest;'
grep -Fq 'fnc match_token_ids(' "$guest"
grep -Fq 'pub fnc main(): int {' "$guest"
grep -Fq 'return 42;' "$guest"
test "$(grep -c 'match_token_ids(' "$guest")" -ge 17
echo "ATTO_NATS_TOKEN_ID_SOURCE_BLOB=$expected"
echo "ATTO_NATS_SCALAR_LLVM_COMPILER_EXECUTED=false"
