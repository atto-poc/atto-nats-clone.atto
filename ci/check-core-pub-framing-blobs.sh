#!/usr/bin/env bash
# Source integrity only. Does NOT attest actual compiler/guest execution.
set -euo pipefail
cd "$(dirname "$0")/.."
guest=tests/guest/native_nio_nats_pub_framing.atto
junit=tests/compiler/AttoNatsNativeNioPubFramingGuestTest.java
expected_guest=5f7a2d5af3aa09bd6b1c9f44be92bda8d7b5c682
expected_junit=a1ab50a2488dfa7f41c3cad14f3bbea51e9d9a3c
test "$(git hash-object "$guest")" = "$expected_guest"
test "$(git hash-object "$junit")" = "$expected_junit"
test "$(git rev-parse "HEAD:$guest")" = "$expected_guest"
test "$(git rev-parse "HEAD:$junit")" = "$expected_junit"
test "$(head -n 1 "$guest")" = 'use namespace guest;'
grep -Fq "$expected_guest" "$junit"
test "$(grep -c '@Test' "$junit")" -eq 5
echo "ATTO_CORE_PUB_GUEST_BLOB=$expected_guest"
echo "ATTO_CORE_PUB_JUNIT_BLOB=$expected_junit"
echo "ATTO_CORE_PUB_GUEST_EXECUTED=false"
