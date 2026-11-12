#!/usr/bin/env bash
# Source integrity ONLY; cannot assert compiler-executed sealed actor state.
set -euo pipefail
cd "$(dirname "$0")/.."
atto=src/core/sealed_subscription_index_v1.atto
model=tools/reference/src/sealed_index_v1.rs
expected_atto=0bb7383afc99be8f518ebc282be001cff3874923
expected_model=7db88de92a9120f6291a211fd09689cb7fafc3a9
test "$(git hash-object "$atto")" = "$expected_atto"
test "$(git hash-object "$model")" = "$expected_model"
test "$(git rev-parse "HEAD:$atto")" = "$expected_atto"
test "$(git rev-parse "HEAD:$model")" = "$expected_model"
test "$(head -n 1 "$atto")" = 'use namespace core;'
grep -Fq 'state {' "$atto"
grep -Fq 'self.handle_state(critical[write]' "$atto"
grep -Fq 'self.handle_state(critical[read]' "$atto"
test "$(git hash-object tests/compiler/AttoNatsSealedIndexCompilerAdmissionTest.java)" = "6b47e8e3c4ce8741df5305e04560d6a7288862ed"
test "$(git rev-parse HEAD:tests/compiler/AttoNatsSealedIndexCompilerAdmissionTest.java)" = "6b47e8e3c4ce8741df5305e04560d6a7288862ed"
grep -Fq 'pub mod sealed_index_v1;' tools/reference/src/lib.rs
test "$(grep -c '#\[test\]' "$model")" -eq 9
# The receive handler must remain explicit user-mail deny-all, and any future
# new routing admission needs independent authorization and native tests.
grep -Fq 'receive(ActorMail<int> mail): void {' "$atto"
grep -Fq 'Deliberate default DENY' "$atto"
echo "SEALED_INDEX_SOURCE_ATTO_GIT_BLOB=$expected_atto"
echo "SEALED_INDEX_REFERENCE_MODEL_GIT_BLOB=$expected_model"
echo "SEALED_INDEX_REFERENCE_TEST_COUNT=9"
echo "SEALED_INDEX_POSITIVE_COMPILER_TEST_SOURCE_PINNED=true"
echo "SEALED_INDEX_ACTUAL_ATTO_GUEST_EXECUTED=false"
echo "SEALED_INDEX_AUTHENTICATED_RUNTIME_RW_LOANS=false"
echo "SEALED_INDEX_MULTICLIENT_MSG_DELIVERED=false"
