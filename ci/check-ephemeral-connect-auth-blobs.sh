#!/usr/bin/env bash
# Integrity only. A test-only per-JUnit secret is injected after this check.
set -euo pipefail
cd "$(dirname "$0")/.."
guest=tests/guest/native_nio_nats_ephemeral_auth.atto
junit=tests/compiler/AttoNatsNativeNioEphemeralAuthGuestTest.java
guest_sha=5c9b57cb696a3175bb34f9c90d4d753c5638724b
junit_sha=567fc58f5f0c48fa6721fc80d98a1cb7a2750c1b
test "$(git hash-object "$guest")" = "$guest_sha"
test "$(git hash-object "$junit")" = "$junit_sha"
test "$(git rev-parse "HEAD:$guest")" = "$guest_sha"
test "$(git rev-parse "HEAD:$junit")" = "$junit_sha"
test "$(head -n 1 "$guest")" = 'use namespace guest;'
grep -Fq "$guest_sha" "$junit"
grep -Fq '__EXPECTED_AUTH_TOKEN_BYTES__' "$guest"
test "$(grep -c '@Test' "$junit")" -eq 8
echo "ATTO_EPHEMERAL_AUTH_GUEST_BLOB=$guest_sha"
echo "ATTO_EPHEMERAL_AUTH_JUNIT_BLOB=$junit_sha"
echo "ATTO_EPHEMERAL_AUTH_COMPILER_EXECUTED=false"
echo "ATTO_EPHEMERAL_AUTH_PRODUCTION_READY=false"
