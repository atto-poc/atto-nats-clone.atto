#!/usr/bin/env bash
# Source integrity only. Does NOT attest actual compiler/guest execution.
set -euo pipefail
cd "$(dirname "$0")/.."
guest=tests/guest/native_nio_nats_pub_framing.atto
junit=tests/compiler/AttoNatsNativeNioPubFramingGuestTest.java
expected_guest=92df44bfa3524997f3aface0c982b73bb3b83a6d
expected_junit=902f443ac33e95729727693c12582728822c57ad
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
