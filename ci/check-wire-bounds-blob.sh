#!/usr/bin/env bash
# Exact Git blob pin for the Atto byte helpers. Does NOT run a compiler.
set -euo pipefail
cd "$(dirname "$0")/.."
source_file="src/net/wire_bounds.atto"
test_file="tests/compiler/AttoNatsWireBoundsGuestTest.java"
expected="$(sed -nE 's/.*EXPECTED_SOURCE_BLOB = "([[:xdigit:]]{40})";/\1/p' "$test_file")"
if [[ ! "$expected" =~ ^[[:xdigit:]]{40}$ ]]; then
  echo "ATTO_WIRE_BOUNDS_PIN_INVALID" >&2
  exit 1
fi
actual="$(git hash-object "$source_file")"
if [[ "$actual" != "$expected" ]]; then
  echo "ATTO_WIRE_BOUNDS_BLOB_MISMATCH expected=$expected actual=$actual" >&2
  exit 1
fi
test "$(head -n 1 "$source_file")" = 'use namespace net;'
echo "ATTO_WIRE_BOUNDS_SOURCE_GIT_BLOB=$actual"
echo "ATTO_WIRE_BOUNDS_GUEST_EXECUTED=false"
