#!/usr/bin/env bash
# Authorized same-machine compiler checkout only; never fetch or publish
# private compiler source to another organization or GitHub CI carrier.
set -euo pipefail
umask 077
if [[ "${ATTO_AUTHORIZED_LOCAL_COMPILER_EXECUTION:-}" != "true" ]]; then
  echo "LOCAL_COMPILER_EXECUTION_NOT_AUTHORIZED" >&2
  exit 2
fi
: "${ATTO_COMPILER_CHECKOUT:?absolute preauthorized compiler checkout}"
: "${ATTO_COMPILER_SHA:?exact 40-hex compiler commit}"
: "${ATTO_COMPILER_TREE:?exact 40-hex compiler tree}"
: "${ATTO_NATS_SOURCE_SHA:?exact 40-hex AttoNATS commit}"
: "${ATTO_NATS_TREE:?exact 40-hex AttoNATS tree}"
for name in ATTO_COMPILER_SHA ATTO_COMPILER_TREE ATTO_NATS_SOURCE_SHA ATTO_NATS_TREE; do
  value="${!name}"
  if [[ ! "$value" =~ ^[0-9a-f]{40}$ ]]; then
    echo "INVALID_PIN=$name" >&2
    exit 2
  fi
done
if [[ "$ATTO_COMPILER_CHECKOUT" != /* || -L "$ATTO_COMPILER_CHECKOUT" ]]; then
  echo "COMPILER_CHECKOUT_NOT_ABSOLUTE_OR_SYMLINK" >&2
  exit 2
fi
nats="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
compiler="$(cd "$ATTO_COMPILER_CHECKOUT" && pwd -P)"
if [[ "$nats" == "$compiler" ]]; then
  echo "COMPILER_AND_APPLICATION_MUST_BE_SEPARATE" >&2
  exit 2
fi
test "$(git -C "$compiler" rev-parse HEAD)" = "$ATTO_COMPILER_SHA"
test "$(git -C "$compiler" rev-parse HEAD^{tree})" = "$ATTO_COMPILER_TREE"
test "$(git -C "$nats" rev-parse HEAD)" = "$ATTO_NATS_SOURCE_SHA"
test "$(git -C "$nats" rev-parse HEAD^{tree})" = "$ATTO_NATS_TREE"
test -f "$compiler/pom.xml"
guest="src/net/wire_bounds.atto"
junit="tests/compiler/AttoNatsWireBoundsGuestTest.java"
test -f "$nats/$guest"
test -f "$nats/$junit"
expected="$(sed -nE 's/.*EXPECTED_SOURCE_BLOB = "([0-9a-f]{40})";/\1/p' "$nats/$junit")"
if [[ ! "$expected" =~ ^[0-9a-f]{40}$ ]]; then
  echo "MISSING_EXACT_GUEST_PIN" >&2
  exit 2
fi
test "$(git -C "$nats" hash-object "$guest")" = "$expected"
test "$(head -n 1 "$nats/$guest")" = 'use namespace net;'
guest_blob="$(git -C "$nats" hash-object "$guest")"
test_blob="$(git -C "$nats" hash-object "$junit")"
# HEAD/tree alone do not prove that the working files being executed are
# committed there. Prevent tampering or accidental uncommitted test changes.
for tracked in "$guest" "$junit" ci/run-local-wire-bounds-junit.sh; do
  disk_blob="$(git -C "$nats" hash-object "$tracked")"
  committed_blob="$(git -C "$nats" rev-parse "HEAD:$tracked")"
  if [[ "$disk_blob" != "$committed_blob" ]]; then
    echo "UNCOMMITTED_EXACT_TEST_INPUT=$tracked" >&2
    exit 2
  fi
done
command -v java >/dev/null
command -v mvn >/dev/null
version="$(java -version 2>&1)"
if ! grep -Eq 'version "25([.+"]|$)' <<<"$version" ||
   ! grep -Eiq 'GraalVM' <<<"$version"; then
  echo "REQUIRES_GRAALVM_JAVA_25" >&2
  exit 2
fi
work="$(mktemp -d)"
cleanup() {
  git -C "$compiler" worktree remove --force "$work/compiler" >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT
# Ephemeral worktree only within the trusted runner. No network/git push.
git -C "$compiler" worktree add --detach "$work/compiler" "$ATTO_COMPILER_SHA" >/dev/null
test "$(git -C "$work/compiler" rev-parse HEAD)" = "$ATTO_COMPILER_SHA"
test "$(git -C "$work/compiler" rev-parse HEAD^{tree})" = "$ATTO_COMPILER_TREE"
test -d "$work/compiler/src/test/java/dev/oreslang"
mkdir -p "$work/compiler/guest/atto-nats"
cp "$nats/$guest" "$work/compiler/guest/atto-nats/wire_bounds.atto"
cp "$nats/$junit" "$work/compiler/src/test/java/dev/oreslang/AttoNatsWireBoundsGuestTest.java"
test "$(git hash-object "$work/compiler/guest/atto-nats/wire_bounds.atto")" = "$guest_blob"
test "$(git hash-object "$work/compiler/src/test/java/dev/oreslang/AttoNatsWireBoundsGuestTest.java")" = "$test_blob"
(
  cd "$work/compiler"
  mvn -B -ntp '-P!native-thread-unix' \
    '-Dtest=AttoNatsWireBoundsGuestTest' \
    '-Dsurefire.failIfNoSpecifiedTests=true' \
    '-DfailIfNoTests=true' test
)
report="$work/compiler/target/surefire-reports/TEST-dev.oreslang.AttoNatsWireBoundsGuestTest.xml"
if [[ ! -s "$report" ]]; then
  echo "ATTO_WIRE_BOUNDS_JUNIT_REPORT_MISSING" >&2
  exit 1
fi
suite="$(grep -m1 '<testsuite ' "$report")"
for key in skipped errors failures; do
  if [[ ! "$suite" =~ ${key}=\"0\" ]]; then
    echo "ATTO_WIRE_BOUNDS_JUNIT_NOT_GREEN=$key" >&2
    exit 1
  fi
done
if [[ ! "$suite" =~ tests=\"([0-9]+)\" ]] || (( ${BASH_REMATCH[1]:-0} < 1 )); then
  echo "ATTO_WIRE_BOUNDS_JUNIT_LESS_THAN_ONE_TEST" >&2
  exit 1
fi
echo "ATTO_WIRE_BOUNDS_GUEST_EXECUTED=PASS"
echo "ATTO_COMPILER_SOURCE_SHA=$ATTO_COMPILER_SHA"
echo "ATTO_COMPILER_TREE=$ATTO_COMPILER_TREE"
echo "ATTO_NATS_SOURCE_SHA=$ATTO_NATS_SOURCE_SHA"
echo "ATTO_NATS_TREE=$ATTO_NATS_TREE"
echo "ATTO_WIRE_BOUNDS_GUEST_GIT_BLOB=$guest_blob"
echo "ATTO_WIRE_BOUNDS_JUNIT_GIT_BLOB=$test_blob"
