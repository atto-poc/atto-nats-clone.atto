#!/usr/bin/env bash
# SHA consistency check only: never claim a real compiler/guest execution.
set -euo pipefail
cd "$(dirname "$0")/.."
source_file="tests/guest/native_nio_nats_preface.atto"
test_file="tests/compiler/AttoNatsNativeNioPrefaceGuestTest.java"
expected="$(sed -nE 's/.*EXPECTED_GUEST_BLOB = "([[:xdigit:]]{40})";/\\1/p' "$test_file")"
if [[ ! "$expected" =~ ^[[:xdigit:]]{40}$ ]]; then
  echo "NATIVE_GUEST_PIN_INVALID" >&2
  exit 1
fi
actual="$(git hash-object "$source_file")"
if [[ "$actual" != "$expected" ]]; then
  echo "NATIVE_GUEST_BLOB_MISMATCH expected=$expected actual=$actual" >&2
  exit 1
fi
test "$(head -n 1 "$source_file")" = 'use namespace guest;'
echo "NATIVE_GUEST_CANONICAL_BLOB=$actual"
echo "NATIVE_GUEST_COMPILER_EXECUTED=false"
