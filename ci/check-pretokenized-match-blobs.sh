#!/usr/bin/env bash
# Byte-exact source-only admission; not compiler, LLVM or performance evidence.
set -euo pipefail
cd "$(dirname "$0")/.."
check() {
  local path="$1" sha="$2"
  test "$(git hash-object "$path")" = "$sha"
  test "$(git rev-parse "HEAD:$path")" = "$sha"
}
check src/core/pretokenized_subjects.atto 1363e61ae08a1f960157345c33010cc0ebfc7068
check tests/guest/pretokenized_nats_match.atto 3923f6c2f7d72c652cec0b76c6bef3b04c37ee09
check tests/compiler/AttoNatsPretokenizedMatchGuestTest.java 404ee061f329ee7fb16348e5d7eace9733ec47c5
test "$(head -n 1 src/core/pretokenized_subjects.atto)" = 'use namespace core;'
test "$(head -n 1 tests/guest/pretokenized_nats_match.atto)" = 'use namespace guest;'
grep -Fq 'pub matches_prevalidated(borrow NatsSubjectTokens published): bool {' src/core/pretokenized_subjects.atto
grep -Fq 'rt borrow published' tests/guest/pretokenized_nats_match.atto
grep -Fq 'ATTO_NATS_TOKEN_MATCH_PASS' tests/guest/pretokenized_nats_match.atto
grep -Fq 'OresCompiler.parseAndTypeCheck(joined)' tests/compiler/AttoNatsPretokenizedMatchGuestTest.java
echo "ATTO_NATS_PRETOKENIZED_CORE_BLOB=1363e61ae08a1f960157345c33010cc0ebfc7068"
echo "ATTO_NATS_PRETOKENIZED_GUEST_BLOB=3923f6c2f7d72c652cec0b76c6bef3b04c37ee09"
echo "SOURCE_ONLY_CHECK=PASS"
echo "LLVM_NATIVE_EXECUTION=NOT_VERIFIED_BY_THIS_CHECK"
