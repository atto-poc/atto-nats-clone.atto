#!/usr/bin/env bash
# Byte-exact source checks only. Not compiler execution or auth/routing proof.
set -euo pipefail
cd "$(dirname "$0")/.."
guest=tests/guest/native_nio_nats_control_admission.atto
junit=tests/compiler/AttoNatsNativeNioControlAdmissionGuestTest.java
guest_sha=3b724ed21f232c0422bdaa324c9ef8bf0f919666
junit_sha=41bfd65498134730a78ed1a69497b622e38df0e3
test "$(git hash-object "$guest")" = "$guest_sha"
test "$(git hash-object "$junit")" = "$junit_sha"
test "$(git rev-parse "HEAD:$guest")" = "$guest_sha"
test "$(git rev-parse "HEAD:$junit")" = "$junit_sha"
test "$(head -n 1 "$guest")" = 'use namespace guest;'
grep -Fq "$guest_sha" "$junit"
test "$(grep -c '@Test' "$junit")" -eq 7
echo "ATTO_CONTROL_ADMISSION_GUEST_BLOB=$guest_sha"
echo "ATTO_CONTROL_ADMISSION_JUNIT_BLOB=$junit_sha"
echo "ATTO_CONTROL_ADMISSION_COMPILER_EXECUTED=false"
echo "ATTO_CONTROL_ADMISSION_AUTHENTICATED=false"
echo "ATTO_CONTROL_ADMISSION_SUBSCRIPTIONS_REGISTERED=false"
